use crate::exam;
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Request},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use include_dir::{Dir, include_dir};
use serde::Serialize;
use sqlx::SqlitePool;

static WEB: Dir = include_dir!("$CARGO_MANIFEST_DIR/web/dist");

#[derive(Clone, Serialize)]
pub struct TeacherStatus {
    pub data_dir: String,
    pub student_url: String,
    pub exam_judge: bool,
}

async fn asset(Path(name): Path<String>) -> Response {
    if name.ends_with(".wasm") || name.ends_with(".bin") {
        let Some(file) = WEB.get_file(format!("assets/{name}.gz")) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let mime = if name.ends_with(".wasm") {
            "application/wasm"
        } else {
            "application/octet-stream"
        };
        return (
            [
                (header::CONTENT_TYPE, mime),
                (header::CONTENT_ENCODING, "gzip"),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            Body::from(file.contents()),
        )
            .into_response();
    }
    let mime = match name.rsplit_once('.') {
        Some((_, "gz")) if name.contains(".tar") => "application/gzip",
        Some((_, "js")) => "text/javascript",
        Some((_, "css")) => "text/css",
        Some((_, "ttf")) => "font/ttf",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match WEB.get_file(format!("assets/{name}")) {
        Some(file) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            Body::from(file.contents()),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub(crate) fn page(file: &str) -> Router {
    let html = WEB.get_file(file).unwrap().contents_utf8().unwrap();
    Router::new()
        .route("/", get(move || async move { Html(html) }))
        .route("/assets/{name}", get(asset))
}

pub(crate) async fn local_only(
    axum::extract::State(csrf): axum::extract::State<String>,
    req: Request,
    next: Next,
) -> Response {
    let headers = req.headers();
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    if (!req.method().is_safe()
        && headers
            .get("x-csrf-token")
            .is_none_or(|v| v != csrf.as_str()))
        || host != Some("127.0.0.1:8080")
        || headers
            .get(header::ORIGIN)
            .is_some_and(|v| v != "http://127.0.0.1:8080")
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

pub fn teacher(
    status: TeacherStatus,
    pool: SqlitePool,
    csrf: String,
    backups: &crate::backup::Backups,
) -> Router {
    let key = csrf.clone();
    let portable = status.student_url.is_empty();
    let app = page("teacher.html").merge(if portable {
        let review = crate::marking::review_routes(pool.clone());
        if status.exam_judge {
            review.merge(crate::judge::routes(pool.clone(), true))
        } else {
            Router::new()
        }
    } else {
        crate::marking::routes(pool.clone())
    });
    let app = if portable {
        app.route(
            "/admin/api/sample/monitor",
            get(exam::monitor).with_state(pool),
        )
    } else {
        app.merge(crate::bank::routes(pool.clone()))
            .merge(crate::judge::cases(pool.clone()))
            .merge(exam::teacher(pool))
            .merge(backups.package_routes())
    };
    app
        .route(
            "/admin/api/status",
            get(move || async move { Json(serde_json::json!({"data_dir":status.data_dir,"student_url":status.student_url,"csrf":key,"portable":portable,"exam_judge":status.exam_judge,"browser_ready":!portable && crate::browser::available()})) }),
        )
        .merge(backups.routes())
        .layer(middleware::from_fn_with_state(csrf,local_only))
}

pub fn student(pool: SqlitePool) -> Router {
    page("student.html")
        .route(
            "/browser",
            get(|| async {
                Html(
                    WEB.get_file("student.html")
                        .unwrap()
                        .contents_utf8()
                        .unwrap(),
                )
            }),
        )
        .route("/browser/ExamBrowser.zip", get(crate::browser::download))
        .merge(exam::student(pool))
        .route(
            "/api/status",
            get(|| async { Json(std::collections::BTreeMap::<String, String>::new()) }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;
    async fn read(app: Router, path: &str, host: &str) -> (StatusCode, String) {
        let res = app
            .oneshot(
                Request::builder()
                    .uri(path)
                    .header("host", host)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let code = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1000000)
            .await
            .unwrap();
        (code, String::from_utf8(bytes.to_vec()).unwrap())
    }
    #[tokio::test]
    async fn separate_entries() {
        let pool = SqlitePool::connect_lazy("sqlite::memory:").unwrap();
        let student = || super::student(pool.clone());
        let admin = teacher(
            TeacherStatus {
                data_dir: "private-dir".into(),
                student_url: "url".into(),
                exam_judge: false,
            },
            pool.clone(),
            String::from("test"),
            &crate::backup::Backups::new("data".into(), "backups".into()),
        );
        let host = "127.0.0.1:8080";
        assert!(read(admin.clone(), "/", host).await.1.contains("教师端"));
        assert!(read(student(), "/", host).await.1.contains("学生端"));
        assert!(
            read(admin.clone(), "/admin/api/status", host)
                .await
                .1
                .contains("private-dir")
        );
        assert_eq!(read(admin, "/admin/api/status", "other").await.0, 403);
        for path in ["/admin/api/status", "/teacher.html", "/admin", "/exam.db"] {
            assert_eq!(read(student(), path, host).await.0, 404);
        }
        assert!(
            !read(student(), "/api/status", host)
                .await
                .1
                .contains("private-dir")
        );
    }
}
