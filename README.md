# Kblog

一个小型个人博客引擎：Rust + Axum + MiniJinja + SQLite。

[中文](README.md) · [English](README_en.md)

## 这是什么

单进程的博客服务，把 SQLite 里的内容渲染成静态风格的页面：文章归档和碎念。没有前端构建步骤，没有 JS 框架，数据库就是一个 SQLite 文件。自带一个无鉴权的后台，可以在浏览器里新建、编辑、删除文章与碎念，并维护站点设置，正文用 Vditor 编辑。

内容可以通过后台编辑，也可以直接写库维护，见[内容管理](#内容管理)。

## 特性

- **服务端渲染**：MiniJinja 模板 + 按页面拆分的 CSS，深浅色模式跟随系统 `prefers-color-scheme`
- **前台只读**：公开路由没有任何写端点；改库只发生在后台的 POST 保存
- **正文是预渲染 HTML**：入库前由后台编辑器（Vditor，浏览器侧 Lute 转换）或库外工具生成，服务端原样直出，不做任何 Markdown 转换；`markdown` 列另存源文备查
- **完整后台**：`/admin` 内容列表，可新建、编辑、删除文章与碎念，可改 slug / 时间 / 摘要，另有站点设置页；正文用 Vditor 编辑。没有鉴权，不要对公网暴露
- **资源管理**：`/admin/resources` 上传图片与常见文件，列表可复制链接、打开、删除；文件存到 `UPLOADS_PATH` 目录（默认 `uploads/`），固定以 `/uploads/` 对外服务，编辑器里上传 / 粘贴图片会直接插入该地址
- **零外部依赖部署**：只需一个二进制 + SQLite 文件 + `templates/`、`assets/` 与上传目录
- **响应压缩**：gzip / brotli（`tower-http` CompressionLayer）

## 快速开始

需要 Rust 1.85 以上（`Cargo.toml` 使用 `edition = "2024"`）。

```bash
git clone https://github.com/korbinZhang/kblog.git
cd kblog
cargo run
```

不需要提前建 `data/`：`DATABASE_PATH` 的父目录不存在时会在启动时创建。

启动日志：

```
INFO kblog: 日志初始化成功!
INFO kblog::config: 配置初始化成功!
INFO kblog::db: 数据库连接成功
INFO kblog::db: 数据库初始化完成
INFO kblog: 服务器启动: http://127.0.0.1:3000
```

打开 <http://127.0.0.1:3000>。此时库里没有文章，归档页是空的。发布构建用 `cargo build --release`，产物在 `target/release/kblog`（crate 名就是 `kblog`）。

## 配置

全部配置来自环境变量，启动时通过 `dotenvy` 读取同目录 `.env`（可选）。可以先从模板复制一份：

```bash
cp .env.example .env
```

某一项未设置时使用 `src/config.rs` 里的内置默认值。

| 变量 | 默认值 | 说明 |
|---|---|---|
| `WEB_ADDR` | `127.0.0.1` | 监听地址 |
| `WEB_PORT` | `3000` | 监听端口 |
| `TEMPLATES_PATH` | `templates` | 模板目录 |
| `ASSETS_PATH` | `assets` | 静态目录，由 fallback 直接提供 |
| `UPLOADS_PATH` | `uploads` | 上传资源目录，启动时自动创建，固定通过 `/uploads/` 访问 |
| `DATABASE_PATH` | `data/data.db` | SQLite 文件，连父目录一起在启动时创建 |
| `ADMIN_PATH` | `admin` | 后台路径前缀，访问地址如 `/admin` |

站点标题、描述、URL 这些运营信息存在数据库 `settings` 表，不占环境变量。`Config::init()` 会把配置结构体完整打印到日志，所以敏感值不该往这里加——现在也没有需要保密的值了。

## 内容管理

在浏览器打开 `http://127.0.0.1:3000/admin` 进入内容列表：两张表分别列出文章和碎念，支持新建、编辑、删除，右上角可进站点设置（站点名称 / 描述 / URL）。

- **新建文章**需要填标题、slug、时间和正文；slug 全站唯一，重复会带着错误提示原地重渲染。时间接受 `YYYY-MM-DD HH:MM:SS` 或 `YYYY-MM-DD HH:MM`。
- **编辑**可以同时改 slug 和 datetime；改 slug 后旧地址立即失效，编辑页会跳转到新地址。文章详情 URL 里的年份由 datetime 推导。
- **删除**是 POST 端点，列表行和编辑页都有入口，浏览器会弹 `confirm` 二次确认，删除不可撤销。
- **碎念**同样支持新建、编辑、删除，只有时间与正文两个字段。
- **站点设置**写入 `settings` 表，站点 URL 必须为空或以 `http://` / `https://` 开头。
- **资源管理**在 `/admin/resources`：可多选上传、按修改时间倒序浏览缩略图或文件列表，复制链接、打开或删除。上传接口有类型白名单（图片与 pdf / zip / 音视频 / 文本等），单文件上限 20MB；编辑器里上传或粘贴图片会走同一接口并直接插入 `/uploads/...` 地址。

保存时前端把 Vditor 的 Markdown 源文写入 `markdown`，把渲染后的 HTML 写入 `content`——服务端仍然不做任何转换，页面直出的依旧是入库前的成品 HTML。

也可以继续用任意 SQLite 客户端直接写库，例如 `sqlite3 data/data.db`。

```sql
-- 写一篇：content 是最终要直出的 HTML，markdown 存对应的源文备查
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

-- 记一条碎念
INSERT INTO thinkings (datetime, content, markdown) VALUES (
  '2026-11-20 09:00:00', '<p>今天把后台整个拆掉了。</p>', '今天把后台整个拆掉了。'
);

-- 给某篇开特性开关（meta 是 JSON 对象，两张表都有这一列）
UPDATE posts SET meta = '{"math": true}' WHERE slug = 'rust-async-tutorial';

-- 站点信息（首次启动写入的是内置默认值）
UPDATE settings SET value = '我的站' WHERE key = 'site_name';
UPDATE settings SET value = 'https://example.com' WHERE key = 'site_url';
```

几个必须知道的约束：

- **服务端不做任何转换，`content` 写什么页面就出什么。** 正文以 `| safe` 直出，标签是否闭合、要不要包 `<p>`、实体怎么转义都由生成 HTML 的那一步负责。`content` 为空就是空正文，不会回退去渲染 `markdown`。
- **`markdown` 列只是源文存档**，当前没有任何查询读它，改它不影响页面。往它写 Markdown 时注意 SQLite 字符串字面量不解析 `\n`，真实换行要在引号里直接换行或用 `char(10)` 拼接。
- **碎念正文同样是 HTML**，和文章共用 `assets/content.css` 的排版。
- **`slug` 要自己给，且全站唯一**。`idx_posts_slug` 是 UNIQUE 索引，撞了报 `UNIQUE constraint failed: posts.slug`，没有程序会替你改写或加后缀。
- `datetime` 写 `'YYYY-MM-DD HH:MM:SS'` 文本。归档页按它的年份分组，详情页按它显示日期。
- 详情页地址是 `/blog/{年份}/{slug}`，其中年份由 `datetime` 决定。路由不校验 URL 里那一段年份，随便填什么都能打开同一篇文章。
- 插进去就公开，没有草稿状态。删除是 `DELETE FROM posts WHERE slug = '...'`，不可撤销。
- `posts` 表不再有 `updated_at`：那列只服务于已删除的后台编辑页，没有代码再读写它。
- **`meta` 存的是这一篇的渲染配置，值为 JSON 对象**，约定写特性开关而不是资源路径：`'{"math": true, "mermaid": true}'`。开关到 CSS/JS 的映射由程序维护，作者不往库里写路径，日后换 CDN 不必刷数据。未识别的键当前忽略；列是 `NOT NULL DEFAULT '{}'`，普通 INSERT 不用管它，`'{}'` 就等于全部走默认渲染。**当前 `meta` 只是被读出来，还没有任何开关真正接入渲染**，写了不会改变页面输出。

### 旧库补 `meta` / `markdown` 列

同样是 `CREATE TABLE IF NOT EXISTS` 的原因，加列之前已经存在的库不会自动拿到这些列。`meta` 已经被读查询引用，缺列时文章页和碎念页会直接报 `no such column: meta`；`markdown` 当前没人读，缺列不影响页面，但写入时会报 `no such column: markdown`。手工补一次即可：

```sql
ALTER TABLE posts     ADD COLUMN meta TEXT NOT NULL DEFAULT '{}';
ALTER TABLE thinkings ADD COLUMN meta TEXT NOT NULL DEFAULT '{}';
ALTER TABLE posts     ADD COLUMN markdown TEXT NOT NULL DEFAULT '';
ALTER TABLE thinkings ADD COLUMN markdown TEXT NOT NULL DEFAULT '';
```

SQLite 会给存量行回填默认值，正文不受影响。

存量行的 `content` 还是 Markdown 源文，换成新语义后会被当成 HTML 原样直出（标题、列表全部失效）。按当前设计不做自动迁移，要么重灌内容，要么用你自己的工具把这批行渲染成 HTML 再写回。

### 从带后台的旧库升级

`create_tables()` 用的是 `CREATE TABLE IF NOT EXISTS`，改 DDL 不会动到已存在的库。程序也不再过滤 `published`，所以旧库里的草稿会**立刻全部公开**。要么先清掉这些行，要么手工删列：

```sql
DELETE FROM posts WHERE published = 0;      -- 想保留就先把正文合并到已发布的行
DELETE FROM admin_sessions;
DELETE FROM settings WHERE key IN ('admin_password', 'about_content', 'author');  -- 这几个键程序不再读
DROP INDEX IF EXISTS idx_posts_published;   -- 必须先删, 否则下一条报 "no such column: published"
ALTER TABLE posts DROP COLUMN published;
ALTER TABLE posts DROP COLUMN updated_at;
```

留着 `published` / `updated_at` 两列不删也能跑——程序不读它们——唯一的后果就是上面那条草稿公开。

## 路由

| 路径 | 说明 |
|---|---|
| `/`、`/blog`、`/blog/{year}` | 文章年度归档，缺省年份取最新一篇所在年份；库里没有文章时回落当年 |
| `/blog/{year}/{slug}` | 文章详情，slug 不存在返回 404 |
| `/thinking`、`/thinking/{year}` | 碎念列表 |
| `/admin` | 后台内容列表（前缀由 `ADMIN_PATH` 配置） |
| `/admin/post/new` | 新建文章：GET 表单，POST 创建 |
| `/admin/post/{slug}` | 编辑文章：GET 表单，POST 保存（可改 slug） |
| `/admin/post/{slug}/delete` | 删除文章，仅 POST |
| `/admin/thinking/new` | 新建碎念：GET 表单，POST 创建 |
| `/admin/thinking/{id}` | 编辑碎念：GET 表单，POST 保存 |
| `/admin/thinking/{id}/delete` | 删除碎念，仅 POST |
| `/admin/settings` | 站点设置：GET 表单，POST 保存 |
| `/admin/resources` | 资源管理：GET 列表页，POST multipart 上传（返回 Vditor 兼容 JSON） |
| `/admin/resources/delete` | 删除资源，仅 POST |
| `/uploads/{file}` | 上传资源文件（ServeDir 静态服务） |

未命中的路径一律 404（后台列表带不带尾斜杠都可以）。除后台的 POST 端点外，其余非 GET/HEAD 方法的请求返回 405。

## 项目结构

```
src/
  main.rs        路由与前台/后台 handler、AppState
  config.rs      环境变量读取与默认值
  db.rs          SQLite 建表、读查询与后台更新
templates/       base / blog / thinkings / post / admin / admin_post / admin_thinking / admin_settings / admin_resources
assets/          base / nav / content / blog / thinkings / post 六个 CSS、admin.css、顶栏的 theme.js 与 nav.js、后台编辑器的 admin_editor.js 与资源管理页的 admin_resources.js、本地托管的 vditor/、图标
uploads/         上传资源（gitignore，位置可通过 UPLOADS_PATH 修改，固定以 /uploads/ 提供）
data/            SQLite 数据文件（gitignore）
```

## 数据模型

`src/db.rs::create_tables()` 用裸 DDL 建表，无迁移框架：

```
settings(key PK, value)   site_name / site_description / site_url
posts(id PK, slug UK, title, description, content, markdown, meta, datetime)
thinkings(id PK, datetime, content, markdown, meta)
```

两张表的 `content` 都是**最终 HTML**，`markdown` 是生成它的源文（`NOT NULL DEFAULT ''`，只存档不读取）。

配套的索引是 `idx_posts_datetime`、`idx_posts_slug`（UNIQUE）和 `idx_thinkings_datetime`。

## 安全

前台仍是纯读；写入口只有后台的 POST 端点（新建、保存、删除、站点设置）。**后台目前没有鉴权**，也没有会话和 CSRF 防护，只应在本机或受信网络内使用；把 `ADMIN_PATH` 改成不常见的前缀只能减少扫描噪音，不能替代鉴权。

模板开启 HTML 自动转义（MiniJinja 默认不认 `.jinja` 后缀，必须显式打开，否则标题和摘要会成为持久化 XSS）。标题、摘要、站点描述一律转义后输出；只有文章正文和碎念正文以 `| safe` 原样直出，因为 `content` 本身就是入库前准备好的 HTML。

正因如此，服务端不做任何白名单转换：`content` 里写 `<script>` 就会输出 `<script>`。前提因此很明确：**写进库的东西都被当作你自己的内容**。一旦引入不可信来源（投稿、爬虫、多作者），HTML 必须在入库前先过 `ammonia` 一类白名单消毒。

上传接口同样没有鉴权。服务端只接受白名单内的扩展名（图片与常见文档 / 音视频），单文件 20MB、单次请求 50MB 上限，文件名会清洗并剥掉路径；文件与站点同源直出，**SVG 可以携带脚本**，只应上传可信文件。`ADMIN_PATH` 不允许设为 `uploads` 或其子路径——该前缀保留给上传文件。

## 已知限制

- 后台没有鉴权，也没有 CSRF 防护（同源表单之外的写请求不会被拒绝），只应在本机或受信网络内使用
- 仓库内不含 Markdown 渲染器：正文 HTML 由后台编辑器（Vditor 内置的 Lute）或站外工具产出，标签闭合和转义都在那一步负责
- `markdown` 列只进不出：建表有它、页面和查询都不用它
- 没有发布 / 草稿状态，插进去就公开
- 没有 RSS / 站点地图 / 评论 / 标签分类
- `meta` 列只到「存下来并读进 handler」，还没有开关接入渲染，写它暂时不改变页面
- 无自动化测试；前后台行为靠手工验证

发现安全问题时请勿公开提 issue，直接联系维护者。

## 许可

[MIT](LICENSE) © 2026 korbin
