//! The Mac's private web proxy forwards the face picker here. No periodic work.
use axum::Router;
use std::{io, net::Ipv4Addr, path::Path};
use tokio::net::TcpListener;
use tower_http::services::ServeDir;

fn site(root: &Path) -> Router {
    Router::new().fallback_service(ServeDir::new(root))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    // Never serve a working directory or the rest of Keys' application data.
    let root = std::env::home_dir()
        .ok_or_else(|| io::Error::other("missing home directory"))?
        .join("Library/Application Support/ccez-keys/faces");
    for asset in ["index.html", "data/faces.json"] {
        std::fs::File::open(root.join(asset))?;
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 8819)).await?;
    axum::serve(listener, site(&root)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use std::fs;
    use tower::ServiceExt;

    #[tokio::test]
    async fn picker_and_assets_are_read_only_and_confined_to_the_site() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("faces");
        fs::create_dir_all(root.join("data")).unwrap();
        fs::write(tmp.path().join("private"), "outside").unwrap();
        fs::write(root.join("index.html"), "choisir").unwrap();
        fs::write(root.join("faces.html"), "choisir").unwrap();
        fs::write(root.join("data/faces.json"), "[]").unwrap();
        for (method, url, status, content) in [
            ("GET", "/", 200, "choisir"),
            ("GET", "/faces.html", 200, "choisir"),
            ("GET", "/data/faces.json?v=1", 200, "[]"),
            ("HEAD", "/data/faces.json", 200, ""),
            ("GET", "/%2e%2e/private", 404, ""),
            ("GET", "/data/", 404, ""),
            ("POST", "/", 405, ""),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(url)
                .body(Body::empty())
                .unwrap();
            let response = site(&root).oneshot(request).await.unwrap();
            assert_eq!(response.status(), status, "{method} {url}");
            assert_eq!(to_bytes(response.into_body(), 100).await.unwrap(), content);
        }
    }
}
