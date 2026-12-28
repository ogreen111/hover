//! Local Census lookup. Do not send a query to an external geocoder.
use std::{collections::HashMap, sync::LazyLock};

const STATES: &str = "al alabama|ak alaska|az arizona|ar arkansas|ca california|co colorado|ct connecticut|de delaware|dc district of columbia|fl florida|ga georgia|hi hawaii|id idaho|il illinois|in indiana|ia iowa|ks kansas|ky kentucky|la louisiana|me maine|md maryland|ma massachusetts|mi michigan|mn minnesota|ms mississippi|mo missouri|mt montana|ne nebraska|nv nevada|nh new hampshire|nj new jersey|nm new mexico|ny new york|nc north carolina|nd north dakota|oh ohio|ok oklahoma|or oregon|pa pennsylvania|pr puerto rico|ri rhode island|sc south carolina|sd south dakota|tn tennessee|tx texas|ut utah|vt vermont|va virginia|wa washington|wv west virginia|wi wisconsin|wy wyoming";

#[derive(Debug)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

type Index = HashMap<&'static str, Vec<(&'static str, f64, f64)>>;
static CITIES: LazyLock<Index> = LazyLock::new(|| {
    let mut cities = Index::new();
    for row in include_str!("weather-places.txt").lines() {
        let mut fields = row.split('|');
        let city = fields.next().unwrap();
        cities.entry(city).or_default().push((
            fields.next().unwrap(),
            fields.next().unwrap().parse().unwrap(),
            fields.next().unwrap().parse().unwrap(),
        ));
    }
    cities
});

pub(crate) fn is_state(text: &str) -> bool {
    STATES
        .split('|')
        .filter_map(|s| s.split_once(' '))
        .any(|(code, name)| text == code || text == name)
}

// An ambiguous place keeps its city and time range for a state clarification.
pub fn lookup(goal: &str) -> Option<Result<Place, (crate::weather::Request, String)>> {
    if goal.len() > 512 {
        return None;
    }
    let text = goal
        .trim_end_matches(['.', '?', '!'])
        .replace(',', " ")
        .to_lowercase();
    if !text.contains("weather") && !text.contains("forecast") {
        return None;
    }
    let words: Vec<_> = text.split_whitespace().collect();
    let mut found = None;
    for start in 0..words.len() {
        for end in start + 1..=words.len().min(start + 10) {
            let city = words[start..end].join(" ");
            let Some(rows) = CITIES.get(city.as_str()) else {
                continue;
            };
            for &(state, lat, lon) in rows {
                let full = STATES
                    .split('|')
                    .find_map(|pair| pair.strip_prefix(state).and_then(|s| s.strip_prefix(' ')))?;
                let rest = words[end..].join(" ");
                let suffix = if rest == full || rest.starts_with(&format!("{full} ")) {
                    full
                } else {
                    state
                };
                let name = format!("{city}, {suffix}");
                let Some(request) = crate::weather::parse(goal, &name) else {
                    continue;
                };
                if found.is_some() {
                    return Some(Err((request, city)));
                }
                found = Some(Ok(Place { name, lat, lon }));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_a_single_exact_place() {
        for goal in [
            "Weather in Portland, Oregon tomorrow",
            "Hourly weather for Portland OR",
            "Weather through this Saturday in Portland Oregon",
        ] {
            let city = lookup(goal).unwrap().unwrap();
            assert!((city.lon + 122.65).abs() < 0.1, "{goal}");
        }
        assert!(lookup("Weather in Portland").unwrap().is_err());
        assert!(lookup("Weather in Portland, Maine").unwrap().unwrap().lon > -71.);
        assert!(lookup("Weather for Chicago").unwrap().unwrap().lat > 41.);
        for goal in [
            "Weather in Portland and open Mail",
            "open weather in Chicago",
            "weather in fake city xy",
            "weather in Portland, Utah",
        ] {
            assert!(lookup(goal).is_none(), "{goal}");
        }
    }
}
