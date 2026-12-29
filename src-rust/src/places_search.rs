use crate::settings::{request, Keys};
use anyhow::{ensure, Result};
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::time::Duration;

const SEARCH: &str = "https://places.googleapis.com/v1/places:searchText";
const MASK: &str = "places.displayName,places.rating,places.userRatingCount,places.priceLevel,places.formattedAddress,places.googleMapsUri";
const LIMIT: usize = 5;

pub(crate) async fn search(http: &Client, keys: &Keys, topic: &str) -> Result<Vec<Value>> {
    search_at(http, keys, topic, SEARCH).await
}

async fn search_at(http: &Client, keys: &Keys, topic: &str, url: &str) -> Result<Vec<Value>> {
    let key = keys.need("google_places")?;
    let topic = topic.trim();
    ensure!(
        !topic.is_empty() && topic.len() <= 1024,
        "Invalid Google Places query"
    );
    let payload = json!({"textQuery": topic, "pageSize": LIMIT}).to_string();
    // A streaming body cannot be replayed by the client's protocol retry policy.
    let body = reqwest::Body::wrap_stream(futures_util::stream::once(async move {
        Ok::<_, std::io::Error>(payload)
    }));
    let req = http
        .post(url)
        .timeout(Duration::from_secs(10))
        .header("X-Goog-Api-Key", key)
        .header("X-Goog-FieldMask", MASK)
        .header("Content-Type", "application/json")
        .body(body);
    let reply = request(req, "Google Places").await?;
    Ok(reply["places"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(row)
        .take(LIMIT)
        .collect())
}

fn row(place: &Value) -> Option<Value> {
    let name = place["displayName"]["text"].as_str()?.trim();
    let source = Url::parse(place["googleMapsUri"].as_str()?).ok()?;
    if name.is_empty()
        || source.scheme() != "https"
        || source.port().is_some()
        || !source.username().is_empty()
        || source.password().is_some()
        || !matches!(
            source.host_str(),
            Some("maps.google.com" | "www.google.com" | "google.com")
        )
        || !(source.path() == "/maps"
            || source.path().starts_with("/maps/")
            || source.host_str() == Some("maps.google.com") && source.path() == "/")
    {
        return None;
    }
    let price = match place["priceLevel"].as_str() {
        Some("PRICE_LEVEL_FREE") => "Free",
        Some("PRICE_LEVEL_INEXPENSIVE") => "$",
        Some("PRICE_LEVEL_MODERATE") => "$$",
        Some("PRICE_LEVEL_EXPENSIVE") => "$$$",
        Some("PRICE_LEVEL_VERY_EXPENSIVE") => "$$$$",
        _ => "",
    };
    Some(json!({
        "places": true, "name": name, "title": name, "source": source.as_str(),
        "rating": place["rating"].as_f64().unwrap_or_default(),
        "reviews": place["userRatingCount"].as_u64().unwrap_or_default(),
        "price": price, "location": place["formattedAddress"].as_str().unwrap_or_default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        http::{HeaderMap, StatusCode},
        routing::post,
        Json, Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[tokio::test]
    async fn one_masked_call_per_search_and_no_ai_key_fallback() {
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let app = Router::new().route("/search", post(move |headers: HeaderMap, Json(query): Json<Value>| async move {
            let n = count.fetch_add(1, Ordering::SeqCst);
            assert_eq!(headers["x-goog-api-key"], "fixture");
            assert_eq!(headers["x-goog-fieldmask"], MASK);
            assert_eq!(query, json!({"textQuery":"cafes", "pageSize":5}));
            if n > 0 {
                return (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error":"fixture cafes"})));
            }
            let place = json!({"displayName":{"text":"Cafe"}, "rating":4.5, "userRatingCount":32,
                "priceLevel":"PRICE_LEVEL_MODERATE", "formattedAddress":"Main St",
                "googleMapsUri":"https://maps.google.com/?cid=123"});
            (StatusCode::OK, Json(json!({"places":vec![place; 7]})))
        }));
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/search", socket.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let http = Client::builder().no_proxy().build().unwrap();
        let keys = Keys::with("google_places");
        assert!(keys.status()["google_places"]);
        assert!(!keys.present("google"));
        assert!(search_at(&http, &Keys::with("google"), "cafes", &url)
            .await
            .is_err());
        assert!(search_at(&http, &keys, " ", &url).await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let rows = search_at(&http, &keys, " cafes ", &url).await.unwrap();
        assert_eq!(rows.len(), 5);
        assert_eq!(
            rows[0],
            json!({"places":true, "title":"Cafe", "name":"Cafe", "rating":4.5,
            "reviews":32, "price":"$$", "location":"Main St", "source":"https://maps.google.com/?cid=123"})
        );
        let err = search_at(&http, &keys, "cafes", &url).await.unwrap_err();
        assert_eq!(crate::settings::failed_status(&err), Some(429));
        assert!(!format!("{err:?}").contains("fixture"));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        server.abort();
    }

    #[test]
    fn requires_a_google_maps_link_and_name() {
        let mut place = json!({"displayName":{"text":"Cafe"}});
        for link in [
            "http://maps.google.com/maps",
            "https://www.google.com.evil.test/maps",
            "https://www.google.com/url",
        ] {
            place["googleMapsUri"] = json!(link);
            assert!(row(&place).is_none());
        }
        place["googleMapsUri"] = json!("https://www.google.com/maps/place/Cafe");
        let result = row(&place).unwrap();
        assert_eq!(result["reviews"], 0);
        assert_eq!(result["price"], "");
        place["displayName"] = Value::Null;
        assert!(row(&place).is_none());
    }
}
