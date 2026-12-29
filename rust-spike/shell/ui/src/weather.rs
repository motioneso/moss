//! Today's header weather: the current reading and today's range for the saved place.
//! It reads the Weather package and links to Weather settings when there is no place or no reading.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{self, WeatherToday};
use crate::frame::Icon;
use crate::icons;

/// The Weather pane in Settings.
pub const WEATHER_SETTINGS: &str = "/settings/weather";

/// Icon path data and the lucide class name for a weather icon word.
pub fn icon_for(name: &str) -> (&'static str, &'static str) {
    match name {
        "sun" => (icons::SUN, "sun"),
        "cloud-sun" => (icons::CLOUD_SUN, "cloud-sun"),
        "cloud-rain" => (icons::CLOUD_RAIN, "cloud-rain"),
        "cloud-snow" => (icons::CLOUD_SNOW, "cloud-snow"),
        "wind" => (icons::WIND, "wind"),
        _ => (icons::CLOUD, "cloud"),
    }
}

pub fn unit_symbol(unit: &str) -> &'static str {
    if unit == "metric" {
        "C"
    } else {
        "F"
    }
}

/// The range line under the condition, or nothing when today's range is missing.
pub fn outlook_line(wx: &WeatherToday) -> Option<String> {
    wx.today
        .as_ref()
        .map(|day| format!("High {}° · Low {}°", day.high, day.low))
}

#[derive(Clone)]
enum Phase {
    Loading,
    Ready(WeatherToday),
    NoPlace,
    Unavailable,
}

#[component]
pub fn HeroWeather() -> impl IntoView {
    let phase = RwSignal::new(Phase::Loading);
    spawn_local(async move {
        phase.set(match api::weather_today().await {
            Ok(Some(wx)) => Phase::Ready(wx),
            Ok(None) => Phase::NoPlace,
            Err(_) => Phase::Unavailable,
        });
    });
    move || match phase.get() {
        Phase::Loading => ().into_any(),
        Phase::NoPlace => view! {
            <div class="today-hero__weather" id="weather">
                <p class="jds-band__note">
                    <a href=WEATHER_SETTINGS>"Choose a place for weather"</a>
                </p>
            </div>
        }
        .into_any(),
        Phase::Unavailable => view! {
            <div class="today-hero__weather" id="weather">
                <p class="jds-band__note" role="status">
                    "Weather could not be loaded. "
                    <a href=WEATHER_SETTINGS>"Weather settings"</a>
                </p>
            </div>
        }
        .into_any(),
        Phase::Ready(wx) => {
            let (svg, name) = icon_for(&wx.icon);
            let outlook = outlook_line(&wx);
            view! {
                <div class="today-hero__weather" id="weather">
                    <div class="wx-now">
                        <Icon svg=svg name=name size=24 />
                        <strong>{format!("{}°", wx.temp)}<small>{unit_symbol(&wx.unit)}</small></strong>
                    </div>
                    <div class="wx-outlook">
                        <strong>{wx.condition.clone()}</strong>
                        {outlook.map(|line| view! { <span>{line}</span> })}
                    </div>
                </div>
            }.into_any()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::WeatherDay;

    fn reading(today: Option<WeatherDay>) -> WeatherToday {
        WeatherToday {
            temp: 68,
            condition: "Clear".into(),
            icon: "sun".into(),
            unit: "imperial".into(),
            today,
            forecast: vec![],
        }
    }

    #[test]
    fn the_range_line_uses_todays_range() {
        let wx = reading(Some(WeatherDay { high: 72, low: 58 }));
        assert_eq!(outlook_line(&wx).as_deref(), Some("High 72° · Low 58°"));
        assert_eq!(outlook_line(&reading(None)), None);
    }

    #[test]
    fn the_unit_symbol_follows_the_unit() {
        assert_eq!(unit_symbol("metric"), "C");
        assert_eq!(unit_symbol("imperial"), "F");
    }

    #[test]
    fn unknown_icons_fall_back_to_a_cloud() {
        assert_eq!(icon_for("sun").1, "sun");
        assert_eq!(icon_for("tornado").1, "cloud");
    }
}
