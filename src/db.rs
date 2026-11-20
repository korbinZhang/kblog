use super::config::Config;
use chrono::{Local, NaiveDateTime};
use sqlx::{Pool, Sqlite, sqlite::SqlitePoolOptions};
use std::collections::HashMap;

const SAMPLE_POST_MARKDOWN: &str = r#"## 标题与行内样式

### 三级标题

**粗体**、*斜体*、~~删除线~~、`行内代码`、[链接](https://example.com) 与图片：

![站点图标](/android-chrome-192x192.png)

> 引用文本

## 列表

- 无序列表项
- 另一项
  1. 嵌套的有序列表

1. 第一步
2. 第二步

- [x] 已完成任务
- [ ] 未完成任务

## 代码与表格

```rust
fn main() {
    println!("Hello, World!");
}
```

| 语法 | 示例 |
| ---- | ---- |
| 表格 | 支持 |

---
"#;

const SAMPLE_POST_HTML: &str = r#"<h2>标题与行内样式</h2>
<h3>三级标题</h3>
<p><strong>粗体</strong>、<em>斜体</em>、<del>删除线</del>、<code>行内代码</code>、<a href="https://example.com">链接</a> 与图片：</p>
<p><img src="/android-chrome-192x192.png" alt="站点图标"></p>
<blockquote><p>引用文本</p></blockquote>
<h2>列表</h2>
<ul>
<li>无序列表项</li>
<li>另一项<ol>
<li>嵌套的有序列表</li>
</ol>
</li>
</ul>
<ol>
<li>第一步</li>
<li>第二步</li>
</ol>
<ul>
<li><input type="checkbox" checked disabled> 已完成任务</li>
<li><input type="checkbox" disabled> 未完成任务</li>
</ul>
<h2>代码与表格</h2>
<pre><code class="language-rust">fn main() {
    println!("Hello, World!");
}
</code></pre>
<table>
<thead>
<tr><th>语法</th><th>示例</th></tr>
</thead>
<tbody>
<tr><td>表格</td><td>支持</td></tr>
</tbody>
</table>
<hr>
"#;

#[derive(Clone)]
pub struct Database {
    pool: Pool<Sqlite>,
}

impl Database {
    pub async fn init(config: &Config) -> Self {
        // mode=rwc 只建文件不建父目录, 缺目录时报的是 "unable to open database file", 看不出根因
        if let Some(parent) = std::path::Path::new(&config.database_path).parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .unwrap_or_else(|err| panic!("创建数据目录 {} 失败: {err}", parent.display()));
        }

        let pool = SqlitePoolOptions::new()
            .connect(&format!("sqlite:{}?mode=rwc", config.database_path))
            .await
            .expect("数据库连接失败");

        tracing::info!("数据库连接成功");
        let db = Self { pool };
        db.create_tables().await;
        tracing::info!("数据库初始化完成");
        db
    }

    async fn create_tables(&self) {
        let defaults = vec![
            ("site_name", "Korbin的小站"),
            ("site_description", "网站描述"),
            ("site_url", "http://127.0.0.1:3000"),
        ];

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        )",
        )
        .execute(&self.pool)
        .await
        .unwrap();

        for (key, value) in defaults {
            sqlx::query(
                "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO NOTHING",
            )
            .bind(key)
            .bind(value)
            .execute(&self.pool)
            .await
            .unwrap();
        }

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS thinkings (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            datetime DATETIME NOT NULL,
            content TEXT NOT NULL,
            markdown TEXT NOT NULL DEFAULT '',
            meta TEXT NOT NULL DEFAULT '{}'
        )",
        )
        .execute(&self.pool)
        .await
        .unwrap();

        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_thinkings_datetime ON thinkings(datetime DESC)",
        )
        .execute(&self.pool)
        .await
        .unwrap();

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS posts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            slug TEXT NOT NULL,
            title TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            content TEXT NOT NULL,
            markdown TEXT NOT NULL DEFAULT '',
            meta TEXT NOT NULL DEFAULT '{}',
            datetime DATETIME NOT NULL
        )",
        )
        .execute(&self.pool)
        .await
        .unwrap();

        sqlx::query("CREATE INDEX IF NOT EXISTS idx_posts_datetime ON posts(datetime DESC)")
            .execute(&self.pool)
            .await
            .unwrap();

        sqlx::query("CREATE UNIQUE INDEX IF NOT EXISTS idx_posts_slug ON posts(slug)")
            .execute(&self.pool)
            .await
            .unwrap();

        // 首次运行(以 settings 标记为准)且两张表都为空时写入示例内容,
        // 用户删光内容后重启不会再被回填
        let first_run = sqlx::query(
            "INSERT INTO settings (key, value) VALUES ('initial_content_seeded', '1')
             ON CONFLICT(key) DO NOTHING",
        )
        .execute(&self.pool)
        .await
        .unwrap()
        .rows_affected()
            > 0;
        let (post_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM posts")
            .fetch_one(&self.pool)
            .await
            .unwrap();
        let (thinking_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM thinkings")
            .fetch_one(&self.pool)
            .await
            .unwrap();
        if first_run && post_count == 0 && thinking_count == 0 {
            sqlx::query(
                "INSERT INTO posts (slug, title, description, content, markdown, datetime)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind("markdown-demo")
            .bind("Markdown 语法示例")
            .bind("一篇示例文章，展示常用 Markdown 语法。")
            .bind(SAMPLE_POST_HTML)
            .bind(SAMPLE_POST_MARKDOWN)
            .bind(Local::now().naive_local())
            .execute(&self.pool)
            .await
            .unwrap();

            sqlx::query("INSERT INTO thinkings (datetime, content, markdown) VALUES (?, ?, ?)")
                .bind(Local::now().naive_local())
                .bind("<p>Hello World!!!</p>")
                .bind("Hello World!!!")
                .execute(&self.pool)
                .await
                .unwrap();
        }
    }

    pub async fn year_counts(&self) -> Vec<(u16, i64)> {
        sqlx::query_as(
            "SELECT CAST(strftime('%Y', datetime) AS INTEGER) AS year,
                    COUNT(*) AS count
             FROM thinkings
             GROUP BY year
             ORDER BY year DESC",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    pub async fn thinking_by_year(
        &self,
        year: u16,
    ) -> Option<Vec<(NaiveDateTime, String, String)>> {
        let rows = sqlx::query_as(
            "SELECT datetime, content, meta FROM thinkings
             WHERE strftime('%Y', datetime) = ?
             ORDER BY datetime DESC",
        )
        .bind(year.to_string())
        .fetch_all(&self.pool)
        .await
        .unwrap();
        if rows.is_empty() { None } else { Some(rows) }
    }

    pub async fn latest_year(&self) -> Option<u16> {
        let row: Option<(i64,)> = sqlx::query_as(
            "SELECT CAST(strftime('%Y', datetime) AS INTEGER) FROM thinkings
             ORDER BY datetime DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .unwrap();
        row.map(|(y,)| y as u16)
    }

    pub async fn post_year_counts(&self) -> Vec<(u16, i64)> {
        sqlx::query_as(
            "SELECT CAST(strftime('%Y', datetime) AS INTEGER) AS year,
                    COUNT(*) AS count
             FROM posts
             GROUP BY year
             ORDER BY year DESC",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    pub async fn posts_by_year(
        &self,
        year: u16,
    ) -> Option<Vec<(NaiveDateTime, String, String, String, String, String)>> {
        let rows = sqlx::query_as(
            "SELECT datetime, title, slug, description, content, meta FROM posts
             WHERE strftime('%Y', datetime) = ?
             ORDER BY datetime DESC",
        )
        .bind(year.to_string())
        .fetch_all(&self.pool)
        .await
        .unwrap();
        if rows.is_empty() { None } else { Some(rows) }
    }

    pub async fn latest_post_year(&self) -> Option<u16> {
        let row: Option<(i64,)> = sqlx::query_as(
            "SELECT CAST(strftime('%Y', datetime) AS INTEGER) FROM posts
             ORDER BY datetime DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .unwrap();
        row.map(|(y,)| y as u16)
    }

    pub async fn post_by_slug(
        &self,
        slug: &str,
    ) -> Option<(NaiveDateTime, String, String, String, String, String)> {
        sqlx::query_as(
            "SELECT datetime, title, slug, description, content, meta FROM posts
             WHERE slug = ?",
        )
        .bind(slug)
        .fetch_optional(&self.pool)
        .await
        .unwrap()
    }

    pub async fn admin_posts_by_year(
        &self,
        year: u16,
    ) -> Vec<(NaiveDateTime, String, String)> {
        sqlx::query_as(
            "SELECT datetime, title, slug FROM posts
             WHERE strftime('%Y', datetime) = ?
             ORDER BY datetime DESC",
        )
        .bind(year.to_string())
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// 后台碎念列表需要 id 拼编辑/删除链接, 与前台 thinking_by_year 的列集不同
    pub async fn admin_thinkings_by_year(
        &self,
        year: u16,
    ) -> Vec<(i64, NaiveDateTime, String)> {
        sqlx::query_as(
            "SELECT id, datetime, content FROM thinkings
             WHERE strftime('%Y', datetime) = ?
             ORDER BY datetime DESC",
        )
        .bind(year.to_string())
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    pub async fn post_for_edit(
        &self,
        slug: &str,
    ) -> Option<(NaiveDateTime, String, String, String, String, String)> {
        sqlx::query_as(
            "SELECT datetime, title, description, content, markdown, meta FROM posts
             WHERE slug = ?",
        )
        .bind(slug)
        .fetch_optional(&self.pool)
        .await
        .unwrap()
    }

    pub async fn post_exists(&self, slug: &str) -> bool {
        let row: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM posts WHERE slug = ?")
            .bind(slug)
            .fetch_optional(&self.pool)
            .await
            .unwrap();
        row.is_some()
    }

    pub async fn create_post(
        &self,
        slug: &str,
        title: &str,
        description: &str,
        content: &str,
        markdown: &str,
        datetime: NaiveDateTime,
    ) -> sqlx::Result<()> {
        sqlx::query(
            "INSERT INTO posts (slug, title, description, content, markdown, datetime)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(slug)
        .bind(title)
        .bind(description)
        .bind(content)
        .bind(markdown)
        .bind(datetime)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_post_full(
        &self,
        old_slug: &str,
        slug: &str,
        title: &str,
        description: &str,
        content: &str,
        markdown: &str,
        datetime: NaiveDateTime,
    ) -> sqlx::Result<u64> {
        let result = sqlx::query(
            "UPDATE posts
             SET slug = ?, title = ?, description = ?, content = ?, markdown = ?, datetime = ?
             WHERE slug = ?",
        )
        .bind(slug)
        .bind(title)
        .bind(description)
        .bind(content)
        .bind(markdown)
        .bind(datetime)
        .bind(old_slug)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    pub async fn delete_post(&self, slug: &str) -> sqlx::Result<u64> {
        let result = sqlx::query("DELETE FROM posts WHERE slug = ?")
            .bind(slug)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }

    pub async fn thinking_for_edit(&self, id: i64) -> Option<(NaiveDateTime, String, String)> {
        sqlx::query_as("SELECT datetime, content, markdown FROM thinkings WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .unwrap()
    }

    pub async fn create_thinking(
        &self,
        datetime: NaiveDateTime,
        content: &str,
        markdown: &str,
    ) -> sqlx::Result<i64> {
        let result =
            sqlx::query("INSERT INTO thinkings (datetime, content, markdown) VALUES (?, ?, ?)")
                .bind(datetime)
                .bind(content)
                .bind(markdown)
                .execute(&self.pool)
                .await?;
        Ok(result.last_insert_rowid())
    }

    pub async fn update_thinking_full(
        &self,
        id: i64,
        datetime: NaiveDateTime,
        content: &str,
        markdown: &str,
    ) -> sqlx::Result<u64> {
        let result = sqlx::query(
            "UPDATE thinkings SET datetime = ?, content = ?, markdown = ? WHERE id = ?",
        )
        .bind(datetime)
        .bind(content)
        .bind(markdown)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    pub async fn delete_thinking(&self, id: i64) -> sqlx::Result<u64> {
        let result = sqlx::query("DELETE FROM thinkings WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }

    pub async fn update_settings(&self, items: &[(&str, &str)]) -> sqlx::Result<()> {
        for (key, value) in items {
            sqlx::query(
                "INSERT INTO settings (key, value) VALUES (?, ?)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )
            .bind(key)
            .bind(value)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    pub async fn all_settings(&self) -> sqlx::Result<HashMap<String, String>> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT key, value FROM settings")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().collect())
    }
}
