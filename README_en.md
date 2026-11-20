# Kblog

A small personal blog engine: Rust + Axum + MiniJinja + SQLite.

[中文](README.md) · [English](README_en.md)

## What it is

A single-process blog server that renders whatever is in SQLite into static-looking pages: post archives and notes. No frontend build step, no JS framework, and the database is one SQLite file. An unauthenticated admin UI creates, edits and deletes posts and notes with Vditor, and maintains the site settings.

Content can be edited through the admin UI or maintained by writing to the database directly — see [Managing content](#managing-content).

## Features

- **Server-side rendering** with MiniJinja templates and per-page CSS; light/dark follows `prefers-color-scheme`
- **Read-only public site**: no public endpoint writes; the database changes only through the admin POST save handlers
- **Pre-rendered HTML body**: generated before insert by the admin editor (Vditor's Lute, in the browser) or an external tool, and emitted verbatim — the server converts nothing; a `markdown` column keeps the source for reference
- **Complete admin UI**: a content list at `/admin` with create, edit and delete for posts and notes (including slug and datetime changes), plus a site settings page; body editing uses Vditor. Unauthenticated, so never expose it publicly
- **Resource management**: `/admin/resources` uploads images and common files, then lists them with copy-link / open / delete; files live in the `UPLOADS_PATH` directory (default `uploads/`) and are always served under `/uploads/`; uploading or pasting an image in the editor inserts that URL directly
- **Deployable with no external services**: one binary plus the SQLite file, the `templates/` / `assets/` directories and an uploads directory
- **Response compression**: gzip / brotli (`tower-http` CompressionLayer)

## Quick start

Requires Rust 1.85 or newer (`Cargo.toml` uses `edition = "2024"`).

```bash
git clone https://github.com/korbinZhang/kblog.git
cd kblog
cargo run
```

No need to create `data/` in advance — the `DATABASE_PATH` parent directory is created at startup when it is missing.

Startup log:

```
INFO kblog: 日志初始化成功!
INFO kblog::config: 配置初始化成功!
INFO kblog::db: 数据库连接成功
INFO kblog::db: 数据库初始化完成
INFO kblog: 服务器启动: http://127.0.0.1:3000
```

Open <http://127.0.0.1:3000>. The archive is empty until you insert a post. For a release build use `cargo build --release`; the binary lands in `target/release/kblog`.

## Configuration

Everything comes from environment variables, loaded from an optional `.env` in the working directory via `dotenvy`. Start from the shipped template:

```bash
cp .env.example .env
```

Unset keys fall back to the defaults hardcoded in `src/config.rs`.

| Variable | Default | Purpose |
|---|---|---|
| `WEB_ADDR` | `127.0.0.1` | Bind address |
| `WEB_PORT` | `3000` | Bind port |
| `TEMPLATES_PATH` | `templates` | Template directory |
| `ASSETS_PATH` | `assets` | Static directory, served by the fallback |
| `UPLOADS_PATH` | `uploads` | Upload directory, auto-created at startup, always served under `/uploads/` |
| `DATABASE_PATH` | `data/data.db` | SQLite file, created at startup together with its parent directory |
| `ADMIN_PATH` | `admin` | Admin path prefix, e.g. `/admin` |

Site name, description and URL live in the `settings` table, not in the environment. `Config::init()` pretty-prints the whole struct to the log, so nothing sensitive belongs there — and there is nothing left that needs to be secret.

## Managing content

Open `http://127.0.0.1:3000/admin` in a browser. Two tables list posts and notes; each row can be edited or deleted, and the top bar links to create forms and the site settings page.

- **Creating a post** needs title, slug, datetime and body. The slug is unique site-wide; a duplicate re-renders the form with an error. Datetime accepts `YYYY-MM-DD HH:MM:SS` or `YYYY-MM-DD HH:MM`.
- **Editing** can also change the slug and datetime. A renamed slug stops serving the old address and the editor redirects to the new one; the year in the public post URL is derived from the datetime.
- **Deleting** is a POST endpoint available from the list and the editor; the browser asks for confirmation and the deletion is irreversible.
- **Notes** support the same create / edit / delete flow, with only datetime and body fields.
- **Site settings** write to the `settings` table; the site URL must be empty or start with `http://` / `https://`.
- **Resource management** lives at `/admin/resources`: multi-select upload, a grid of thumbnails or files ordered by modification time, copy link, open and delete. Uploads pass a type whitelist (images and pdf / zip / audio / video / text) with a 20MB per-file cap; uploading or pasting an image inside the editor uses the same endpoint and inserts the `/uploads/...` URL.

On save the browser submits the Vditor Markdown source into `markdown` and its rendered HTML into `content` — the server still transforms nothing, and pages keep emitting the finished HTML that was stored.

You can also keep writing to the database with any SQLite client, e.g. `sqlite3 data/data.db`.

```sql
-- a post; content is the HTML to emit, markdown keeps the source it came from
INSERT INTO posts (slug, title, description, content, markdown, datetime) VALUES (
  'rust-async-tutorial',
  'Rust 异步入门',
  '从 futures 到 tokio 的一条主线',
  '<p>第一段正文。</p>

<h2>小标题</h2>

<ul><li>列表项</li></ul>

<table>
<tr><th>甲</th><th>乙</th></tr>
<tr><td>1</td><td>2</td></tr>
</table>
',
  '第一段正文。

## 小标题

- 列表项

| 甲 | 乙 |
|---|---|
| 1 | 2 |
',
  '2026-11-20 13:30:00'
);

-- a note
INSERT INTO thinkings (datetime, content, markdown) VALUES (
  '2026-11-20 09:00:00', '<p>今天把后台整个拆掉了。</p>', '今天把后台整个拆掉了。'
);

-- enable a per-post feature flag (meta is a JSON object; both tables have the column)
UPDATE posts SET meta = '{"math": true}' WHERE slug = 'rust-async-tutorial';

-- site information (startup seeds the built-in defaults)
UPDATE settings SET value = 'My site' WHERE key = 'site_name';
UPDATE settings SET value = 'https://example.com' WHERE key = 'site_url';
```

Constraints worth knowing:

- **The server transforms nothing: whatever `content` holds is what the page outputs.** Bodies are emitted via `| safe`, so closing tags, `<p>` wrappers and entity escaping are the job of whatever produced the HTML. An empty `content` renders as an empty body — it never falls back to `markdown`.
- **The `markdown` column is an archive only.** No query reads it, so editing it changes nothing on the page. When you do write Markdown into it, remember that SQLite string literals do not process escapes such as `\n`: break the line inside the quotes, or concatenate with `char(10)`.
- **Note bodies are HTML too**, and share the typography in `assets/content.css` with posts.
- **You supply the `slug`, and it must be unique site-wide.** `idx_posts_slug` is a UNIQUE index, so a collision raises `UNIQUE constraint failed: posts.slug` — nothing rewrites or suffixes it for you.
- Write `datetime` as `'YYYY-MM-DD HH:MM:SS'` text. The archive groups by its year and the detail page displays its date.
- A post lives at `/blog/{year}/{slug}`, where the year comes from `datetime`. The route never validates that path segment, so any year opens the same post.
- Inserting publishes. There is no draft state, and `DELETE FROM posts WHERE slug = '...'` is irreversible.
- `posts` no longer has `updated_at`: that column only served the admin edit page, and nothing reads or writes it now.
- **`meta` holds the render configuration for that one entry, as a JSON object.** The convention is feature flags rather than asset paths: `'{"math": true, "mermaid": true}'`. The flag-to-CSS/JS mapping lives in the program, so authors never store a path and moving a CDN does not require rewriting rows. Unrecognized keys are currently ignored; the column is `NOT NULL DEFAULT '{}'`, a plain INSERT can omit it, and `'{}'` means default rendering throughout. **Nothing reads `meta` for output yet** — writing it does not change the page.

### Adding `meta` / `markdown` to an existing database

For the same `CREATE TABLE IF NOT EXISTS` reason, a database that predates a column will not gain it automatically. `meta` is already named by the read queries, so every post and note page fails with `no such column: meta` without it; `markdown` breaks nothing while it is missing, but any INSERT that sets it fails with `no such column: markdown`. Add them once by hand:

```sql
ALTER TABLE posts     ADD COLUMN meta TEXT NOT NULL DEFAULT '{}';
ALTER TABLE thinkings ADD COLUMN meta TEXT NOT NULL DEFAULT '{}';
ALTER TABLE posts     ADD COLUMN markdown TEXT NOT NULL DEFAULT '';
ALTER TABLE thinkings ADD COLUMN markdown TEXT NOT NULL DEFAULT '';
```

SQLite backfills existing rows with the default value and leaves the bodies untouched.

Rows written before this change still hold Markdown in `content`, which the new semantics emit verbatim (headings and lists stop rendering). There is no automatic migration: re-import them, or render those rows to HTML with your own tool and write them back.

### Upgrading a database that still has the admin schema

`create_tables()` uses `CREATE TABLE IF NOT EXISTS`, so editing the DDL never alters an existing file. The program also stopped filtering on `published`, which means drafts in an old database **go public immediately**. Either delete those rows first or drop the leftovers:

```sql
DELETE FROM posts WHERE published = 0;      -- merge them into published rows first if you want to keep them
DELETE FROM admin_sessions;
DELETE FROM settings WHERE key IN ('admin_password', 'about_content', 'author');  -- nothing reads these keys
DROP INDEX IF EXISTS idx_posts_published;   -- required, otherwise the next line fails with "no such column: published"
ALTER TABLE posts DROP COLUMN published;
ALTER TABLE posts DROP COLUMN updated_at;
```

Keeping both columns works too — the program does not read them — and the only consequence is the draft exposure described above.

## Routes

| Path | Purpose |
|---|---|
| `/`, `/blog`, `/blog/{year}` | Yearly post archive; the bare form uses the year of the newest post, falling back to the current year when the database is empty |
| `/blog/{year}/{slug}` | Post detail; 404 when the slug does not exist |
| `/thinking`, `/thinking/{year}` | Notes |
| `/admin` | Admin content list (prefix configured by `ADMIN_PATH`) |
| `/admin/post/new` | Create a post: GET renders the form, POST inserts |
| `/admin/post/{slug}` | Edit a post: GET renders the form, POST saves (slug may change) |
| `/admin/post/{slug}/delete` | Delete a post, POST only |
| `/admin/thinking/new` | Create a note: GET renders the form, POST inserts |
| `/admin/thinking/{id}` | Edit a note: GET renders the form, POST saves |
| `/admin/thinking/{id}/delete` | Delete a note, POST only |
| `/admin/settings` | Site settings: GET renders the form, POST saves |
| `/admin/resources` | Resources: GET lists them, POST multipart uploads (Vditor-compatible JSON) |
| `/admin/resources/delete` | Delete a resource, POST only |
| `/uploads/{file}` | Uploaded files (ServeDir static serving) |

Unknown paths return 404 (the admin list works with or without a trailing slash). Apart from the admin POST endpoints, any method other than GET/HEAD returns 405.

## Layout

```
src/
  main.rs        Router, public/admin handlers, AppState
  config.rs      Env parsing and defaults
  db.rs          SQLite schema, read queries and admin updates
templates/       base / blog / thinkings / post / admin / admin_post / admin_thinking / admin_settings / admin_resources
assets/          base / nav / content / blog / thinkings / post CSS, admin.css, the header theme.js and nav.js, admin_editor.js and admin_resources.js for the admin UI, vendored vditor/, favicons
uploads/         uploaded resources (gitignored; location via UPLOADS_PATH, always served at /uploads/)
data/            SQLite file (gitignored)
```

## Data model

`src/db.rs::create_tables()` runs raw DDL — there is no migration framework:

```
settings(key PK, value)   site_name / site_description / site_url
posts(id PK, slug UK, title, description, content, markdown, meta, datetime)
thinkings(id PK, datetime, content, markdown, meta)
```

In both tables `content` holds the **final HTML** and `markdown` the source it came from (`NOT NULL DEFAULT ''`, stored but never read).

with `idx_posts_datetime`, `idx_posts_slug` (UNIQUE) and `idx_thinkings_datetime`.

## Security

The public site is still read-only; writes exist solely in the admin POST endpoints (create, save, delete, settings). **The admin UI currently has no authentication**, no sessions and no CSRF protection, so it must stay on localhost or a trusted network; changing `ADMIN_PATH` to an unusual prefix only reduces scanner noise — it is not a substitute for authentication.

HTML auto-escaping is explicitly enabled (MiniJinja's default callback ignores the `.jinja` extension, without this a title or description would be stored XSS). Titles, descriptions and the site description are escaped on output; only the post body and the note body are emitted raw via `| safe`, because `content` is HTML prepared before it was stored.

Since the server applies no allowlist of its own, a `<script>` inside `content` is output as a `<script>`. The premise is therefore explicit: **anything written into the database is treated as your own content**. Introduce an untrusted source — guest posts, a crawler, co-authors — and the HTML must pass an allowlist scrubber such as `ammonia` before it is stored.

The upload endpoint has no authentication either. It only accepts a whitelist of extensions (images and common documents / audio / video) with a 20MB per-file and 50MB per-request cap, and file names are sanitized and stripped of any path. Files are served from the same origin; **SVG can carry scripts**, so only upload trusted files. `ADMIN_PATH` must not be `uploads` or a path under it — that prefix belongs to uploaded files.

## Known limitations

- No authentication and no CSRF protection on the admin UI, so it must stay on localhost or a trusted network
- No Markdown renderer on the server: body HTML comes from the admin editor (Vditor's bundled Lute) or an external tool, which is also where closing tags and escaping are handled
- The `markdown` column is write-only: the schema has it, no page or query uses it
- No draft/publish state — inserting publishes
- No RSS, sitemap, comments, or tag/category pages
- `meta` is only stored and read back into the handlers; no flag reaches rendering yet, so writing it changes nothing
- No automated tests; public and admin behavior is verified by hand

Please report security issues privately rather than opening a public issue.

## License

[MIT](LICENSE) © 2026 korbin
