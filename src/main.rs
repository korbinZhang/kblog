mod config;
mod db;

use axum::extract::{DefaultBodyLimit, Form, Multipart, Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::{
    Json, Router,
    routing::{get, post},
};
use chrono::{Datelike, Local, NaiveDateTime};
use config::Config;
use db::Database;
use minijinja::{AutoEscape, Environment, Value, context};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path as FsPath;
use tokio::io::AsyncWriteExt;
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;
use tower_layer::Layer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

const UPLOAD_URL_PREFIX: &str = "/uploads";
const MAX_UPLOAD_FILE_BYTES: usize = 20 * 1024 * 1024;
const MAX_UPLOAD_REQUEST_BYTES: usize = 50 * 1024 * 1024;
const ALLOWED_UPLOAD_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp", "ico", "pdf", "zip", "gz", "mp3",
    "mp4", "webm", "wav", "ogg", "txt", "md",
];
const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp", "ico",
];

#[derive(Clone)]
struct AppState {
    env: Environment<'static>,
    db: Database,
    uploads_path: String,
    admin_base: String,
}

#[derive(Deserialize)]
struct PostForm {
    slug: String,
    title: String,
    description: String,
    datetime: String,
    content: String,
    markdown: String,
}

#[derive(Deserialize)]
struct ThinkingForm {
    datetime: String,
    content: String,
    markdown: String,
}

#[derive(Deserialize)]
struct SettingsForm {
    site_name: String,
    site_description: String,
    site_url: String,
}

#[derive(Deserialize, Default)]
struct EditQuery {
    saved: Option<String>,
}

#[derive(Deserialize, Default)]
struct AdminQuery {
    saved: Option<String>,
    deleted: Option<String>,
    year: Option<u16>,
}

#[derive(Deserialize, Default)]
struct SettingsQuery {
    saved: Option<String>,
}

#[derive(Deserialize, Default)]
struct ResourcesQuery {
    uploaded: Option<String>,
    deleted: Option<String>,
    year: Option<u16>,
}

#[derive(Deserialize)]
struct ResourceDeleteForm {
    name: String,
    year: Option<u16>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct UploadData {
    err_files: Vec<String>,
    succ_map: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct UploadResponse {
    msg: String,
    code: u8,
    data: UploadData,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "debug,tower_http=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();
    tracing::info!("日志初始化成功!");

    let config = Config::init();

    // 上传文件固定挂在 /uploads 前缀下, 后台前缀若与之相同(或为其子路径)会遮蔽文件服务
    let admin_path = config.admin_path.trim_matches('/');
    if admin_path.is_empty()
        || admin_path.eq_ignore_ascii_case("uploads")
        || admin_path.to_ascii_lowercase().starts_with("uploads/")
    {
        panic!("ADMIN_PATH 不能为空, 也不能是 uploads 或其子路径 (该前缀保留给上传文件)");
    }
    if config.uploads_path.trim().is_empty() {
        panic!("UPLOADS_PATH 不能为空");
    }
    std::fs::create_dir_all(&config.uploads_path)
        .unwrap_or_else(|err| panic!("创建上传目录 {} 失败: {err}", config.uploads_path));

    let db = Database::init(&config).await;

    let mut env = Environment::new();
    // 模板后缀是 .jinja, MiniJinja 默认的自动转义回调不覆盖它, 必须显式打开,
    // 否则库里的标题/描述会直接成为持久化 XSS。
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    env.add_function("startswith", |s: &str, prefix: &str| s.starts_with(prefix));
    env.set_loader(minijinja::path_loader(config.templates_path.clone()));

    let app_state = AppState {
        env,
        db,
        uploads_path: config.uploads_path.clone(),
        admin_base: format!("/{}", config.admin_path.trim_matches('/')),
    };
    let admin_base = app_state.admin_base.clone();

    let app = Router::new()
        .route("/", get(handler_archives_last))
        .route("/blog", get(handler_archives_last))
        .route("/blog/{year}", get(handler_archives))
        .route("/blog/{year}/{slug}", get(handler_post))
        .route("/thinking", get(handler_thinking_last))
        .route("/thinking/{year}", get(handler_thinking))
        .route(&admin_base, get(handler_admin))
        .route(&format!("{admin_base}/"), get(handler_admin))
        .route(
            &format!("{admin_base}/post/new"),
            get(handler_admin_post_new).post(handler_admin_post_create),
        )
        .route(
            &format!("{admin_base}/post/{{slug}}"),
            get(handler_admin_post).post(handler_admin_post_save),
        )
        .route(
            &format!("{admin_base}/post/{{slug}}/delete"),
            post(handler_admin_post_delete),
        )
        .route(
            &format!("{admin_base}/thinking/new"),
            get(handler_admin_thinking_new).post(handler_admin_thinking_create),
        )
        .route(
            &format!("{admin_base}/thinking/{{id}}"),
            get(handler_admin_thinking).post(handler_admin_thinking_save),
        )
        .route(
            &format!("{admin_base}/thinking/{{id}}/delete"),
            post(handler_admin_thinking_delete),
        )
        .route(
            &format!("{admin_base}/settings"),
            get(handler_admin_settings).post(handler_admin_settings_save),
        )
        .route(
            &format!("{admin_base}/resources"),
            get(handler_admin_resources)
                .post(handler_admin_resources_upload)
                .layer(DefaultBodyLimit::max(MAX_UPLOAD_REQUEST_BYTES)),
        )
        .route(
            &format!("{admin_base}/resources/delete"),
            post(handler_admin_resources_delete),
        )
        .nest_service(
            UPLOAD_URL_PREFIX,
            ServeDir::new(config.uploads_path.clone()),
        )
        /* 静态资源每次强制协商缓存, 改完 JS/CSS 后浏览器不会再拿旧文件; 未变时走 304 */
        .fallback_service(
            SetResponseHeaderLayer::if_not_present(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-cache"),
            )
            .layer(ServeDir::new(config.assets_path.clone())),
        )
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
        .with_state(app_state);

    let listener =
        tokio::net::TcpListener::bind(format!("{}:{}", config.web_addr, config.web_port))
            .await
            .unwrap();
    tracing::info!("服务器启动: http://{}:{}", config.web_addr, config.web_port);
    let _ = axum::serve(listener, app).await;
}

fn current_year() -> u16 {
    Local::now().naive_local().year() as u16
}

async fn ctx_site(
    db: &Database,
    path: &str,
    title: Option<&str>,
    description: Option<&str>,
) -> Value {
    let settings = db.all_settings().await.unwrap_or_default();
    let get = |key: &str| settings.get(key).cloned().unwrap_or_default();
    let site_name = get("site_name");
    let navs = [("/blog", "文章"), ("/thinking", "思考")]
        .map(|(href, label)| (href, label, path.starts_with(href)));
    context! {
        title => title.map(str::to_string).unwrap_or(site_name.clone()),
        description => description.map(str::to_string).unwrap_or_else(|| get("site_description")),
        brand => site_name,
        site_url => get("site_url"),
        navs => navs,
    }
}

async fn handler_archives_last(
    State(state): State<AppState>,
    req: Request,
) -> Result<Html<String>, StatusCode> {
    let year = state
        .db
        .latest_post_year()
        .await
        .unwrap_or_else(current_year);
    render_archives(state, req, year).await
}

async fn handler_archives(
    State(state): State<AppState>,
    Path(year): Path<u16>,
    req: Request,
) -> Result<Html<String>, StatusCode> {
    render_archives(state, req, year).await
}

async fn handler_post(
    State(state): State<AppState>,
    Path((year, slug)): Path<(u16, String)>,
    req: Request,
) -> Result<Html<String>, StatusCode> {
    let _ = year;
    let post = state
        .db
        .post_by_slug(&slug)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    let (dt, title, _slug, description, content, _meta) = post;

    let template = state
        .env
        .get_template("post.jinja")
        .map_err(template_failed)?;
    let rendered = template
        .render(context! {
            post_title => &title,
            post_date => dt.format("%Y-%m-%d").to_string(),
            // content 存的是入库前就渲染好的 HTML, markdown 列只作源文存档, 不参与渲染
            post_content => content,
            ..ctx_site(&state.db, req.uri().path(), Some(title.as_str()), Some(description.as_str())).await,
        })
        .map_err(template_failed)?;
    Ok(Html(rendered))
}

async fn render_archives(
    state: AppState,
    req: Request,
    year: u16,
) -> Result<Html<String>, StatusCode> {
    let year_counts = state.db.post_year_counts().await;
    let toolbar_tabs: Vec<_> = year_counts
        .iter()
        .map(|&(y, count)| (y, count, y == year))
        .collect();
    let current_count = year_counts
        .iter()
        .find(|&&(y, _)| y == year)
        .map(|&(_, c)| c)
        .unwrap_or(0);
    let total_count: i64 = year_counts.iter().map(|&(_, c)| c).sum();

    let rows = state.db.posts_by_year(year).await.unwrap_or_default();
    let posts: Vec<_> = rows
        .iter()
        .map(|(dt, title, slug, _description, content, _meta)| {
            let word_count = strip_html_tags(content).chars().count();
            context! {
                date => dt.format("%Y-%m-%d").to_string(),
                year => year,
                title => title,
                slug => slug,
                word_count => word_count,
            }
        })
        .collect();

    let template = state
        .env
        .get_template("blog.jinja")
        .map_err(template_failed)?;
    let rendered = template
        .render(context! {
            base_url => "/blog",
            tab_url_prefix => "/blog/",
            count_unit => "篇",
            total_count => total_count,
            toolbar_tabs,
            current_year => year,
            current_count,
            posts,
            ..ctx_site(&state.db, req.uri().path(), None, None).await,
        })
        .map_err(template_failed)?;
    Ok(Html(rendered))
}

/// 模板缺失或渲染失败只该影响当次请求, 记下 minijinja 的原因即可, 不要 panic 掉 worker 线程。
fn template_failed(err: minijinja::Error) -> StatusCode {
    tracing::error!(?err, "模板加载或渲染失败");
    StatusCode::INTERNAL_SERVER_ERROR
}

fn strip_html_tags(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut in_tag = false;
    for c in input.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => result.push(c),
            _ => {}
        }
    }
    result
}

async fn render_thinking(
    state: AppState,
    req: Request,
    year: u16,
) -> Result<Html<String>, StatusCode> {
    let year_counts = state.db.year_counts().await;
    let toolbar_tabs: Vec<_> = year_counts
        .iter()
        .map(|&(y, count)| (y, count, y == year))
        .collect();
    let current_count = year_counts
        .iter()
        .find(|&&(y, _)| y == year)
        .map(|&(_, c)| c)
        .unwrap_or(0);
    let total_count: i64 = year_counts.iter().map(|&(_, c)| c).sum();

    let rows = state.db.thinking_by_year(year).await.unwrap_or_default();
    let total_for_year = rows.len();
    let contents: Vec<(String, String, String, String)> = rows
        .iter()
        .enumerate()
        .map(|(i, (dt, content, _meta))| {
            (
                dt.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                dt.format("%Y年%m月%d日 %H时%M分").to_string(),
                (total_for_year - i).to_string(),
                content.clone(),
            )
        })
        .collect();

    let template = state
        .env
        .get_template("thinkings.jinja")
        .map_err(template_failed)?;
    let rendered = template
        .render(context! {
            tab_url_prefix => "/thinking/",
            count_unit => "篇",
            total_count => total_count,
            toolbar_tabs,
            current_year => year,
            current_count,
            contents,
            ..ctx_site(&state.db, req.uri().path(), None, None).await,
        })
        .map_err(template_failed)?;
    Ok(Html(rendered))
}

fn excerpt(input: &str, max_chars: usize) -> String {
    let text = strip_html_tags(input);
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

/// Location 头只允许 ASCII, 中文 slug 必须编码后再拼跳转地址。
fn encode_path_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn validate_slug(value: &str) -> Result<String, String> {
    let slug = value.trim();
    if slug.is_empty() {
        return Err("slug 不能为空".to_string());
    }
    if slug.contains(['/', '%', '?', '#']) {
        return Err("slug 不能包含 / % ? #".to_string());
    }
    Ok(slug.to_string())
}

fn parse_datetime(value: &str) -> Result<NaiveDateTime, String> {
    for format in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(datetime) = NaiveDateTime::parse_from_str(value.trim(), format) {
            return Ok(datetime);
        }
    }
    Err("时间格式应为 YYYY-MM-DD HH:MM:SS".to_string())
}

struct PostEditor {
    is_new: bool,
    error: Option<String>,
    saved: bool,
    form_action: String,
    delete_url: Option<String>,
    post_url: Option<String>,
    slug: String,
    title: String,
    description: String,
    datetime: String,
    markdown: String,
    content: String,
}

struct ThinkingEditor {
    is_new: bool,
    error: Option<String>,
    saved: bool,
    form_action: String,
    delete_url: Option<String>,
    thinking_url: Option<String>,
    datetime: String,
    markdown: String,
    content: String,
}

async fn render_post_editor(
    state: &AppState,
    editor: PostEditor,
) -> Result<Html<String>, StatusCode> {
    let editor_title = if editor.is_new {
        "新建文章"
    } else {
        "编辑文章"
    };
    let template = state
        .env
        .get_template("admin_post.jinja")
        .map_err(template_failed)?;
    let rendered = template
        .render(context! {
            editor_title,
            form_action => editor.form_action,
            delete_url => editor.delete_url,
            post_url => editor.post_url,
            post_slug => editor.slug,
            post_title => editor.title,
            post_description => editor.description,
            post_datetime => editor.datetime,
            initial_md => editor.markdown,
            initial_html => editor.content,
            error => editor.error,
            saved => editor.saved,
            admin_base => &state.admin_base,
            ..ctx_site(&state.db, &state.admin_base, Some(editor_title), None).await,
        })
        .map_err(template_failed)?;
    Ok(Html(rendered))
}

async fn render_thinking_editor(
    state: &AppState,
    editor: ThinkingEditor,
) -> Result<Html<String>, StatusCode> {
    let editor_title = if editor.is_new {
        "新建碎念"
    } else {
        "编辑碎念"
    };
    let template = state
        .env
        .get_template("admin_thinking.jinja")
        .map_err(template_failed)?;
    let rendered = template
        .render(context! {
            editor_title,
            form_action => editor.form_action,
            delete_url => editor.delete_url,
            thinking_url => editor.thinking_url,
            thinking_datetime => editor.datetime,
            initial_md => editor.markdown,
            initial_html => editor.content,
            error => editor.error,
            saved => editor.saved,
            admin_base => &state.admin_base,
            ..ctx_site(&state.db, &state.admin_base, Some(editor_title), None).await,
        })
        .map_err(template_failed)?;
    Ok(Html(rendered))
}

async fn handler_admin(
    State(state): State<AppState>,
    Query(query): Query<AdminQuery>,
) -> Result<Html<String>, StatusCode> {
    let admin_base = state.admin_base.clone();
    let post_counts = state.db.post_year_counts().await;
    let thinking_counts = state.db.year_counts().await;

    let mut merged: BTreeMap<u16, i64> = BTreeMap::new();
    for &(year, count) in post_counts.iter().chain(thinking_counts.iter()) {
        *merged.entry(year).or_insert(0) += count;
    }

    let selected = query
        .year
        .or_else(|| merged.keys().next_back().copied())
        .unwrap_or_else(current_year);
    let toolbar_tabs: Vec<_> = merged
        .iter()
        .rev()
        .map(|(&year, &count)| (year, count, year == selected))
        .collect();
    let current_count = merged.get(&selected).copied().unwrap_or(0);
    let total_count: i64 = merged.values().sum();

    let post_rows = state.db.admin_posts_by_year(selected).await;
    let posts: Vec<_> = post_rows
        .iter()
        .map(|(dt, title, slug)| {
            let encoded = encode_path_segment(slug);
            context! {
                date => dt.format("%Y-%m-%d").to_string(),
                title => title,
                slug => slug,
                edit_url => format!("{admin_base}/post/{encoded}"),
                delete_url => format!("{admin_base}/post/{encoded}/delete?year={selected}"),
            }
        })
        .collect();

    let thinking_rows = state.db.admin_thinkings_by_year(selected).await;
    let thinkings: Vec<_> = thinking_rows
        .iter()
        .map(|(id, dt, content)| {
            context! {
                id => id,
                date => dt.format("%Y-%m-%d %H:%M").to_string(),
                excerpt => excerpt(content, 80),
                edit_url => format!("{admin_base}/thinking/{id}"),
                delete_url => format!("{admin_base}/thinking/{id}/delete?year={selected}"),
            }
        })
        .collect();

    let template = state
        .env
        .get_template("admin.jinja")
        .map_err(template_failed)?;
    let rendered = template
        .render(context! {
            posts,
            thinkings,
            toolbar_tabs,
            current_year => selected,
            current_count,
            total_count,
            tab_url_prefix => format!("{admin_base}?year="),
            count_unit => "条",
            has_posts => !post_counts.is_empty(),
            has_thinkings => !thinking_counts.is_empty(),
            saved => query.saved.is_some(),
            deleted => query.deleted.is_some(),
            admin_base => &state.admin_base,
            ..ctx_site(&state.db, &state.admin_base, Some("内容管理"), None).await,
        })
        .map_err(template_failed)?;
    Ok(Html(rendered))
}

async fn handler_admin_post_new(State(state): State<AppState>) -> Result<Html<String>, StatusCode> {
    render_post_editor(
        &state,
        PostEditor {
            is_new: true,
            error: None,
            saved: false,
            form_action: format!("{}/post/new", state.admin_base),
            delete_url: None,
            post_url: None,
            slug: String::new(),
            title: String::new(),
            description: String::new(),
            datetime: Local::now()
                .naive_local()
                .format("%Y-%m-%d %H:%M:%S")
                .to_string(),
            markdown: String::new(),
            content: String::new(),
        },
    )
    .await
}

async fn handler_admin_post_create(
    State(state): State<AppState>,
    Form(form): Form<PostForm>,
) -> Result<Response, StatusCode> {
    let rebuild = |error: Option<String>| PostEditor {
        is_new: true,
        error,
        saved: false,
        form_action: format!("{}/post/new", state.admin_base),
        delete_url: None,
        post_url: None,
        slug: form.slug.clone(),
        title: form.title.clone(),
        description: form.description.clone(),
        datetime: form.datetime.clone(),
        markdown: form.markdown.clone(),
        content: form.content.clone(),
    };

    let title = form.title.trim();
    if title.is_empty() {
        return render_post_editor(&state, rebuild(Some("标题不能为空".to_string())))
            .await
            .map(IntoResponse::into_response);
    }
    let slug = match validate_slug(&form.slug) {
        Ok(slug) => slug,
        Err(err) => {
            return render_post_editor(&state, rebuild(Some(err)))
                .await
                .map(IntoResponse::into_response);
        }
    };
    if state.db.post_exists(&slug).await {
        return render_post_editor(&state, rebuild(Some(format!("slug「{slug}」已被占用"))))
            .await
            .map(IntoResponse::into_response);
    }
    let datetime = match parse_datetime(&form.datetime) {
        Ok(datetime) => datetime,
        Err(err) => {
            return render_post_editor(&state, rebuild(Some(err)))
                .await
                .map(IntoResponse::into_response);
        }
    };
    state
        .db
        .create_post(
            &slug,
            title,
            &form.description,
            &form.content,
            &form.markdown,
            datetime,
        )
        .await
        .map_err(|err| {
            tracing::error!(?err, "新建文章失败");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    Ok(Redirect::to(&format!(
        "{}/post/{}?saved=1",
        state.admin_base,
        encode_path_segment(&slug)
    ))
    .into_response())
}

async fn handler_admin_post(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(query): Query<EditQuery>,
) -> Result<Html<String>, StatusCode> {
    let (datetime, title, description, content, markdown, _meta) = state
        .db
        .post_for_edit(&slug)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    let encoded = encode_path_segment(&slug);
    let initial_md = if markdown.trim().is_empty() {
        content.clone()
    } else {
        markdown
    };
    render_post_editor(
        &state,
        PostEditor {
            is_new: false,
            error: None,
            saved: query.saved.is_some(),
            form_action: format!("{}/post/{}", state.admin_base, encoded),
            delete_url: Some(format!("{}/post/{}/delete", state.admin_base, encoded)),
            post_url: Some(format!("/blog/{}/{}", datetime.format("%Y"), encoded)),
            slug,
            title,
            description,
            datetime: datetime.format("%Y-%m-%d %H:%M:%S").to_string(),
            markdown: initial_md,
            content,
        },
    )
    .await
}

async fn handler_admin_post_save(
    State(state): State<AppState>,
    Path(old_slug): Path<String>,
    Form(form): Form<PostForm>,
) -> Result<Response, StatusCode> {
    let encoded_old = encode_path_segment(&old_slug);
    let rebuild = |error: Option<String>| {
        let year = parse_datetime(&form.datetime)
            .map(|datetime| datetime.format("%Y").to_string())
            .unwrap_or_else(|_| current_year().to_string());
        PostEditor {
            is_new: false,
            error,
            saved: false,
            form_action: format!("{}/post/{}", state.admin_base, encoded_old),
            delete_url: Some(format!("{}/post/{}/delete", state.admin_base, encoded_old)),
            post_url: Some(format!("/blog/{}/{}", year, encoded_old)),
            slug: form.slug.clone(),
            title: form.title.clone(),
            description: form.description.clone(),
            datetime: form.datetime.clone(),
            markdown: form.markdown.clone(),
            content: form.content.clone(),
        }
    };

    let title = form.title.trim();
    if title.is_empty() {
        return render_post_editor(&state, rebuild(Some("标题不能为空".to_string())))
            .await
            .map(IntoResponse::into_response);
    }
    let slug = match validate_slug(&form.slug) {
        Ok(slug) => slug,
        Err(err) => {
            return render_post_editor(&state, rebuild(Some(err)))
                .await
                .map(IntoResponse::into_response);
        }
    };
    let datetime = match parse_datetime(&form.datetime) {
        Ok(datetime) => datetime,
        Err(err) => {
            return render_post_editor(&state, rebuild(Some(err)))
                .await
                .map(IntoResponse::into_response);
        }
    };
    if slug != old_slug && state.db.post_exists(&slug).await {
        return render_post_editor(&state, rebuild(Some(format!("slug「{slug}」已被占用"))))
            .await
            .map(IntoResponse::into_response);
    }
    let affected = state
        .db
        .update_post_full(
            &old_slug,
            &slug,
            title,
            &form.description,
            &form.content,
            &form.markdown,
            datetime,
        )
        .await
        .map_err(|err| {
            tracing::error!(?err, "保存文章失败");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    if affected == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Redirect::to(&format!(
        "{}/post/{}?saved=1",
        state.admin_base,
        encode_path_segment(&slug)
    ))
    .into_response())
}

async fn handler_admin_post_delete(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(query): Query<AdminQuery>,
) -> Result<Redirect, StatusCode> {
    let affected = state.db.delete_post(&slug).await.map_err(|err| {
        tracing::error!(?err, "删除文章失败");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    if affected == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Redirect::to(&format!(
        "{}/?deleted=1{}",
        state.admin_base,
        query.year.map(|y| format!("&year={y}")).unwrap_or_default()
    )))
}

async fn handler_admin_thinking_new(
    State(state): State<AppState>,
) -> Result<Html<String>, StatusCode> {
    render_thinking_editor(
        &state,
        ThinkingEditor {
            is_new: true,
            error: None,
            saved: false,
            form_action: format!("{}/thinking/new", state.admin_base),
            delete_url: None,
            thinking_url: None,
            datetime: Local::now()
                .naive_local()
                .format("%Y-%m-%d %H:%M:%S")
                .to_string(),
            markdown: String::new(),
            content: String::new(),
        },
    )
    .await
}

async fn handler_admin_thinking_create(
    State(state): State<AppState>,
    Form(form): Form<ThinkingForm>,
) -> Result<Response, StatusCode> {
    let rebuild = |error: Option<String>| ThinkingEditor {
        is_new: true,
        error,
        saved: false,
        form_action: format!("{}/thinking/new", state.admin_base),
        delete_url: None,
        thinking_url: None,
        datetime: form.datetime.clone(),
        markdown: form.markdown.clone(),
        content: form.content.clone(),
    };

    let datetime = match parse_datetime(&form.datetime) {
        Ok(datetime) => datetime,
        Err(err) => {
            return render_thinking_editor(&state, rebuild(Some(err)))
                .await
                .map(IntoResponse::into_response);
        }
    };
    let id = state
        .db
        .create_thinking(datetime, &form.content, &form.markdown)
        .await
        .map_err(|err| {
            tracing::error!(?err, "新建碎念失败");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    Ok(Redirect::to(&format!("{}/thinking/{}?saved=1", state.admin_base, id)).into_response())
}

async fn handler_admin_thinking(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<EditQuery>,
) -> Result<Html<String>, StatusCode> {
    let (datetime, content, markdown) = state
        .db
        .thinking_for_edit(id)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    let initial_md = if markdown.trim().is_empty() {
        content.clone()
    } else {
        markdown
    };
    render_thinking_editor(
        &state,
        ThinkingEditor {
            is_new: false,
            error: None,
            saved: query.saved.is_some(),
            form_action: format!("{}/thinking/{}", state.admin_base, id),
            delete_url: Some(format!("{}/thinking/{}/delete", state.admin_base, id)),
            thinking_url: Some(format!("/thinking/{}", datetime.format("%Y"))),
            datetime: datetime.format("%Y-%m-%d %H:%M:%S").to_string(),
            markdown: initial_md,
            content,
        },
    )
    .await
}

async fn handler_admin_thinking_save(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<ThinkingForm>,
) -> Result<Response, StatusCode> {
    let rebuild = |error: Option<String>| ThinkingEditor {
        is_new: false,
        error,
        saved: false,
        form_action: format!("{}/thinking/{}", state.admin_base, id),
        delete_url: Some(format!("{}/thinking/{}/delete", state.admin_base, id)),
        thinking_url: None,
        datetime: form.datetime.clone(),
        markdown: form.markdown.clone(),
        content: form.content.clone(),
    };

    let datetime = match parse_datetime(&form.datetime) {
        Ok(datetime) => datetime,
        Err(err) => {
            return render_thinking_editor(&state, rebuild(Some(err)))
                .await
                .map(IntoResponse::into_response);
        }
    };
    let affected = state
        .db
        .update_thinking_full(id, datetime, &form.content, &form.markdown)
        .await
        .map_err(|err| {
            tracing::error!(?err, "保存碎念失败");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    if affected == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Redirect::to(&format!("{}/thinking/{}?saved=1", state.admin_base, id)).into_response())
}

async fn handler_admin_thinking_delete(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<AdminQuery>,
) -> Result<Redirect, StatusCode> {
    let affected = state.db.delete_thinking(id).await.map_err(|err| {
        tracing::error!(?err, "删除碎念失败");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    if affected == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Redirect::to(&format!(
        "{}/?deleted=1{}",
        state.admin_base,
        query.year.map(|y| format!("&year={y}")).unwrap_or_default()
    )))
}

async fn render_settings(
    state: &AppState,
    site_name: String,
    site_description: String,
    site_url: String,
    error: Option<String>,
    saved: bool,
) -> Result<Html<String>, StatusCode> {
    let template = state
        .env
        .get_template("admin_settings.jinja")
        .map_err(template_failed)?;
    let rendered = template
        .render(context! {
            site_name,
            site_description,
            site_url,
            error,
            saved,
            admin_base => &state.admin_base,
            ..ctx_site(&state.db, &state.admin_base, Some("站点设置"), None).await,
        })
        .map_err(template_failed)?;
    Ok(Html(rendered))
}

async fn handler_admin_settings(
    State(state): State<AppState>,
    Query(query): Query<SettingsQuery>,
) -> Result<Html<String>, StatusCode> {
    let settings = state.db.all_settings().await.unwrap_or_default();
    let get = |key: &str| settings.get(key).cloned().unwrap_or_default();
    render_settings(
        &state,
        get("site_name"),
        get("site_description"),
        get("site_url"),
        None,
        query.saved.is_some(),
    )
    .await
}

async fn handler_admin_settings_save(
    State(state): State<AppState>,
    Form(form): Form<SettingsForm>,
) -> Result<Response, StatusCode> {
    let site_name = form.site_name.trim();
    let site_url = form.site_url.trim();
    let site_description = form.site_description.trim();
    if site_name.is_empty() {
        return render_settings(
            &state,
            form.site_name,
            form.site_description,
            form.site_url,
            Some("站点名称不能为空".to_string()),
            false,
        )
        .await
        .map(IntoResponse::into_response);
    }
    if !site_url.is_empty() && !site_url.starts_with("http://") && !site_url.starts_with("https://")
    {
        return render_settings(
            &state,
            form.site_name,
            form.site_description,
            form.site_url,
            Some("站点 URL 需要以 http:// 或 https:// 开头".to_string()),
            false,
        )
        .await
        .map(IntoResponse::into_response);
    }
    state
        .db
        .update_settings(&[
            ("site_name", site_name),
            ("site_description", site_description),
            ("site_url", site_url),
        ])
        .await
        .map_err(|err| {
            tracing::error!(?err, "保存站点设置失败");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    Ok(Redirect::to(&format!("{}/settings?saved=1", state.admin_base)).into_response())
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn file_ext(name: &str) -> String {
    FsPath::new(name)
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// 上传名只保留单段 basename 并清洗字符, 返回 (stem, 小写扩展名)
fn sanitize_upload_name(raw: &str) -> Result<(String, String), String> {
    let base = FsPath::new(raw)
        .file_name()
        .map(|name| name.to_string_lossy().trim().to_string())
        .unwrap_or_default();
    if base.is_empty() || base == "." || base == ".." || base.starts_with('.') {
        return Err("文件名不合法".to_string());
    }
    let (stem, ext) = base.rsplit_once('.').ok_or("文件缺少扩展名")?;
    let ext = ext.to_ascii_lowercase();
    if !ALLOWED_UPLOAD_EXTS.contains(&ext.as_str()) {
        return Err(format!("不支持的文件类型 .{ext}"));
    }
    let stem: String = stem
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let stem = stem.trim_end_matches(['.', ' ', '_']).to_string();
    if stem.is_empty() {
        return Err("文件名不合法".to_string());
    }
    Ok((stem, ext))
}

async fn write_unique_upload(
    dir: &FsPath,
    stem: &str,
    ext: &str,
    data: &[u8],
) -> std::io::Result<String> {
    for n in 0..1000u32 {
        let name = if n == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let path = dir.join(&name);
        // create_new 先占位再写入, 并发同名上传不会互相覆盖
        match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await
        {
            Ok(mut file) => {
                if let Err(err) = file.write_all(data).await {
                    let _ = tokio::fs::remove_file(&path).await;
                    return Err(err);
                }
                return Ok(name);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "同名文件过多",
    ))
}

async fn handler_admin_resources(
    State(state): State<AppState>,
    Query(query): Query<ResourcesQuery>,
) -> Result<Html<String>, StatusCode> {
    let dir = FsPath::new(&state.uploads_path);
    if let Err(err) = tokio::fs::create_dir_all(dir).await {
        tracing::error!(?err, "创建上传目录失败");
    }

    let mut entries: Vec<(std::time::SystemTime, u16, Value)> = Vec::new();
    let mut year_counts: BTreeMap<u16, i64> = BTreeMap::new();
    let mut total_bytes: u64 = 0;
    match tokio::fs::read_dir(dir).await {
        Ok(mut read_dir) => {
            while let Ok(Some(entry)) = read_dir.next_entry().await {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let Ok(file_type) = entry.file_type().await else {
                    continue;
                };
                if !file_type.is_file() {
                    continue;
                }
                let Ok(metadata) = entry.metadata().await else {
                    continue;
                };
                let size = metadata.len();
                let modified = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
                let local = chrono::DateTime::<Local>::from(modified);
                let year = local.year() as u16;
                let ext = file_ext(&name);
                total_bytes += size;
                *year_counts.entry(year).or_insert(0) += 1;
                entries.push((
                    modified,
                    year,
                    context! {
                        url => format!("{UPLOAD_URL_PREFIX}/{}", encode_path_segment(&name)),
                        size => human_size(size),
                        date => local.format("%Y-%m-%d %H:%M").to_string(),
                        ext => ext.to_ascii_uppercase(),
                        is_image => IMAGE_EXTS.contains(&ext.as_str()),
                        name => name.clone(),
                    },
                ));
            }
        }
        Err(err) => tracing::error!(?err, "读取上传目录失败"),
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0));

    let total_count: i64 = year_counts.values().sum();
    let selected = query
        .year
        .or_else(|| year_counts.keys().next_back().copied())
        .unwrap_or_else(current_year);
    let toolbar_tabs: Vec<_> = year_counts
        .iter()
        .rev()
        .map(|(&year, &count)| (year, count, year == selected))
        .collect();
    let current_count = year_counts.get(&selected).copied().unwrap_or(0);
    let files: Vec<Value> = entries
        .into_iter()
        .filter(|(_, year, _)| *year == selected)
        .map(|(_, _, value)| value)
        .collect();

    let template = state
        .env
        .get_template("admin_resources.jinja")
        .map_err(template_failed)?;
    let rendered = template
        .render(context! {
            files,
            total_count,
            current_count,
            toolbar_tabs,
            current_year => selected,
            tab_url_prefix => format!("{}/resources?year=", state.admin_base),
            count_unit => "个",
            total_size => human_size(total_bytes),
            has_files => total_count > 0,
            uploaded => query.uploaded.is_some(),
            deleted => query.deleted.is_some(),
            admin_base => &state.admin_base,
            ..ctx_site(&state.db, &state.admin_base, Some("资源管理"), None).await,
        })
        .map_err(template_failed)?;
    Ok(Html(rendered))
}

/// 上传接口对 Vditor 与资源管理页通用: HTTP 恒为 200,
/// 响应体是 Vditor 约定的 { msg, code, data: { errFiles, succMap } } 结构
async fn handler_admin_resources_upload(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Json<UploadResponse> {
    let dir = FsPath::new(&state.uploads_path).to_path_buf();
    if let Err(err) = tokio::fs::create_dir_all(&dir).await {
        tracing::error!(?err, "创建上传目录失败");
        return Json(UploadResponse {
            msg: "上传目录不可用".to_string(),
            code: 1,
            data: UploadData::default(),
        });
    }

    let mut err_files = Vec::new();
    let mut succ_map = BTreeMap::new();
    let mut fatal: Option<String> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => {
                tracing::warn!(?err, "解析上传请求失败");
                fatal = Some("请求解析失败, 可能超过大小限制".to_string());
                break;
            }
        };
        let Some(raw_name) = field.file_name().map(str::to_string) else {
            continue;
        };
        if raw_name.trim().is_empty() {
            continue;
        }
        let (stem, ext) = match sanitize_upload_name(&raw_name) {
            Ok(parts) => parts,
            Err(err) => {
                err_files.push(format!("{raw_name}（{err}）"));
                continue;
            }
        };
        let data = match field.bytes().await {
            Ok(bytes) => bytes,
            Err(err) => {
                tracing::warn!(?err, %raw_name, "读取上传内容失败");
                fatal = Some("请求解析失败, 可能超过大小限制".to_string());
                break;
            }
        };
        if data.is_empty() {
            err_files.push(format!("{raw_name}（文件为空）"));
            continue;
        }
        if data.len() > MAX_UPLOAD_FILE_BYTES {
            err_files.push(format!(
                "{raw_name}（超过单文件 {} 限制）",
                human_size(MAX_UPLOAD_FILE_BYTES as u64)
            ));
            continue;
        }
        match write_unique_upload(&dir, &stem, &ext, &data).await {
            Ok(stored) => {
                succ_map.insert(
                    stored.clone(),
                    format!("{UPLOAD_URL_PREFIX}/{}", encode_path_segment(&stored)),
                );
            }
            Err(err) => {
                tracing::error!(?err, %raw_name, "写入上传文件失败");
                err_files.push(format!("{raw_name}（写入失败）"));
            }
        }
    }

    let mut msg = fatal.unwrap_or_default();
    if succ_map.is_empty() && err_files.is_empty() && msg.is_empty() {
        msg = "没有收到可上传的文件".to_string();
    } else if !err_files.is_empty() && msg.is_empty() {
        msg = "部分文件未上传".to_string();
    }
    let code = if succ_map.is_empty() || !err_files.is_empty() || !msg.is_empty() {
        1
    } else {
        0
    };

    Json(UploadResponse {
        msg,
        code,
        data: UploadData {
            err_files,
            succ_map,
        },
    })
}

async fn handler_admin_resources_delete(
    State(state): State<AppState>,
    Form(form): Form<ResourceDeleteForm>,
) -> Result<Redirect, StatusCode> {
    let name = form.name.trim();
    let valid = !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && FsPath::new(name).components().count() == 1;
    if !valid {
        return Err(StatusCode::BAD_REQUEST);
    }
    let path = FsPath::new(&state.uploads_path).join(name);
    match tokio::fs::remove_file(&path).await {
        Ok(()) => Ok(Redirect::to(&format!(
            "{}/resources?deleted=1{}",
            state.admin_base,
            form.year.map(|y| format!("&year={y}")).unwrap_or_default()
        ))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err(StatusCode::NOT_FOUND),
        Err(err) => {
            tracing::error!(?err, name, "删除资源失败");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn handler_thinking_last(
    State(state): State<AppState>,
    req: Request,
) -> Result<Html<String>, StatusCode> {
    let year = state.db.latest_year().await.unwrap_or_else(current_year);
    render_thinking(state, req, year).await
}

async fn handler_thinking(
    State(state): State<AppState>,
    Path(year): Path<u16>,
    req: Request,
) -> Result<Html<String>, StatusCode> {
    render_thinking(state, req, year).await
}
