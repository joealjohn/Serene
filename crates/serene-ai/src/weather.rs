//! The weather from Open-Meteo, which is free and needs no key or account. It only gets
//! the name of the town.
use serde_json::Value;
use std::time::Duration;

fn get(net: &ureq::Agent, url: &str, with: &[(&str, &str)]) -> Result<Value, String> {
    let mut r = net.get(url);
    for (k, v) in with {
        r = r.query(k, v);
    }
    let text = r.call().and_then(|mut a| a.body_mut().read_to_string()).map_err(|_| "the weather service didn’t answer")?;
    serde_json::from_str(&text).map_err(|_| "the weather service sent something else".into())
}

/// The World Meteorological Organization's numbers for the sky.
fn sky(code: u64) -> &'static str {
    match code {
        0 => "clear",
        1 | 2 => "partly cloudy",
        3 => "cloudy",
        45 | 48 => "fog",
        51..=57 => "drizzle",
        61..=67 => "rain",
        71..=77 => "snow",
        80..=82 => "showers",
        85 | 86 => "snow showers",
        95..=99 => "thunderstorm",
        _ => "unknown sky",
    }
}

pub fn weather(town: &str) -> Result<String, String> {
    let net: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
    let found = get(&net, "https://geocoding-api.open-meteo.com/v1/search", &[("name", town), ("count", "1"), ("language", "en")])?;
    let p = &found["results"][0];
    let (Some(lat), Some(lon)) = (p["latitude"].as_f64(), p["longitude"].as_f64()) else { return Err(format!("the weather service doesn’t know a town called {town}. Speech recognition gets such names wrong: if you can think of a real town that sounds like it, also from the other hearing, look that one up once, in English letters, and say which town it is. Else ask them")) };
    let w = get(&net, "https://api.open-meteo.com/v1/forecast", &[("latitude", &lat.to_string()), ("longitude", &lon.to_string()), ("timezone", "auto"), ("forecast_days", "4"), ("current", "temperature_2m,apparent_temperature,weather_code,wind_speed_10m,relative_humidity_2m"), ("daily", "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max")])?;
    said(&w, &format!("{}, {}", p["name"].as_str().unwrap_or(town), p["country"].as_str().unwrap_or(""))).ok_or_else(|| "the weather service sent something else".into())
}

fn said(w: &Value, place: &str) -> Option<String> {
    let (c, d) = (&w["current"], &w["daily"]);
    let mut t = format!("Weather in {place}: now {:.0} °C, feels like {:.0}, {}, wind {:.0} km/h, humidity {} %.", c["temperature_2m"].as_f64()?, c["apparent_temperature"].as_f64()?, sky(c["weather_code"].as_u64()?), c["wind_speed_10m"].as_f64()?, c["relative_humidity_2m"].as_u64()?);
    for (i, day) in d["time"].as_array()?.iter().enumerate() {
        t += &format!(" {}: {}, {:.0} to {:.0} °C, rain {} %.", day.as_str()?, sky(d["weather_code"][i].as_u64()?), d["temperature_2m_min"][i].as_f64()?, d["temperature_2m_max"][i].as_f64()?, d["precipitation_probability_max"][i].as_u64().unwrap_or(0));
    }
    Some(t)
}

#[cfg(test)]
mod tests {
    #[test]
    fn puts_the_weather_in_words() {
        let w = serde_json::json!({ "current": { "temperature_2m": 28.6, "apparent_temperature": 32.1, "weather_code": 61, "wind_speed_10m": 9.4, "relative_humidity_2m": 80 }, "daily": { "time": ["2026-12-24"], "weather_code": [3], "temperature_2m_max": [31.2], "temperature_2m_min": [23.9], "precipitation_probability_max": [40] } });
        assert_eq!(super::said(&w, "Paris, France").unwrap(), "Weather in Paris, France: now 29 °C, feels like 32, rain, wind 9 km/h, humidity 80 %. 2026-12-24: cloudy, 24 to 31 °C, rain 40 %.");
        assert!(super::said(&serde_json::json!({}), "x").is_none());
    }

    #[test]
    #[ignore = "asks the real weather service"]
    fn real_weather() {
        println!("{:?}\n{:?}", super::weather("London"), super::weather("Xqzzyvv"));
    }
}
