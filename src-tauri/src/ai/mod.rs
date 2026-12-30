pub mod ollama;
pub mod qwencloud;
use reqwest::{Client, Url};

// Keep the approved recipient fixed for both connection tests and generation.
pub(crate) fn model_endpoint(base: &str, suffix: &str) -> Result<Url, String> {
    let mut url = Url::parse(base.trim()).map_err(|_| "模型地址无效。")?;
    let host = url.host_str().ok_or("模型地址缺少主机名。")?;
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
    if url.scheme() != "https" && !(loopback && url.scheme() == "http") {
        return Err("非本机模型服务必须使用 HTTPS。".into());
    }
    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
        return Err("请填写不含凭据、查询参数或片段的模型基础地址。".into());
    }
    let path = format!("{}/{}", url.path().trim_end_matches('/'), suffix);
    url.set_path(&path);
    Ok(url)
}

pub(crate) fn model_client(timeout_seconds: u64) -> Result<Client, String> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(timeout_seconds))
        .build()
        .map_err(|e| model_request_error("client", &e))
}

pub(crate) fn model_request_error(stage: &str, error: &reqwest::Error) -> String {
    let code = if error.is_timeout() {
        "MODEL_TIMEOUT"
    } else if error.is_connect() {
        "MODEL_CONNECTION_FAILED"
    } else {
        "MODEL_REQUEST_FAILED"
    };
    format!("{code} ({stage})。请检查网络和模型服务配置后重试。")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_endpoints_require_https_except_for_loopback_and_keep_the_base_path() {
        for suffix in ["models", "api/tags", "api/generate", "chat/completions"] {
            for base in ["http://localhost:11434", "http://127.0.0.1", "http://[::1]", "https://example.test/v1/"] {
                let endpoint = model_endpoint(base, suffix).unwrap();
                assert!(endpoint.path().ends_with(suffix));
                if base.contains("/v1") { assert!(endpoint.path().starts_with("/v1/")); }
            }
            for bad in ["file:///tmp", "http://api.example.test", "http://localhost.example.test",
                        "https://a@b.example.test", "https://host/path?secret=example", "https://host/#fragment"] {
                assert!(model_endpoint(bad, suffix).is_err());
            }
        }
    }
}
