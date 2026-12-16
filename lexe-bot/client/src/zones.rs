//! Time zones as a person finds their own: by country, then, in the few
//! countries whose clocks don't all agree, by state or another part.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// The countries, as the file itself describes.
const TABLE: &str = include_str!("zones.tab");

static COUNTRIES: LazyLock<Vec<Country>> =
    LazyLock::new(|| helpers::parse(TABLE));

// --- Views --- //

/// A country, for a list to pick from.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct CountryView {
    /// Its ISO 3166 code, e.g. `DE`.
    pub code: String,
    /// Its name in English.
    pub name: String,
    pub zones: CountryZones,
}

/// A country's time zones, tagged by their `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CountryZones {
    /// The same time everywhere, so picking the country picks its `zone`.
    One { zone: String },
    /// Clocks that differ, so the user picks from a second list.
    Several {
        /// What the second list is of, e.g. `State or time zone`.
        label: String,
        /// The zones that people know by name, e.g. `Eastern Time`, to list
        /// before the `places`. Empty for most countries.
        common: Vec<PlaceView>,
        /// The country's parts, e.g. `Texas`.
        places: Vec<PlaceView>,
    },
}

/// An entry of a country's second list. No two of a country share a name.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PlaceView {
    pub name: String,
    /// The IANA time zone that picking it sets.
    pub zone: String,
}

/// Where an IANA time zone is.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ZoneView {
    /// The `code` of its [`CountryView`].
    pub country: String,
    /// Its name in English, e.g. `Central Time`.
    pub name: String,
    /// What the country's second list says of it, if there is one: its only
    /// place, e.g. `Arizona`, or, as a zone doesn't tell which of several
    /// was picked, its `name`, which the list may lack.
    pub place: String,
}

/// Every country, by name.
#[cfg_attr(feature = "uniffi", uniffi::export)]
pub fn countries() -> Vec<CountryView> {
    COUNTRIES.iter().map(Country::view).collect()
}

/// Where `zone` is, which may be an older name of one. None for a zone of no
/// country, such as `UTC`.
#[cfg_attr(feature = "uniffi", uniffi::export)]
pub fn zone_view(zone: &str) -> Option<ZoneView> {
    COUNTRIES.iter().find_map(|country| country.zone_view(zone))
}

// --- The table --- //

struct Country {
    code: &'static str,
    name: &'static str,
    /// What its parts are called, if its clocks differ.
    label: Option<&'static str>,
    zones: Vec<Zone>,
    /// The parts' names, each with its zone's id. Empty without a `label`.
    places: Vec<(&'static str, &'static str)>,
}

struct Zone {
    id: &'static str,
    name: &'static str,
    common: bool,
    /// Others whose clocks agree with it, and older names.
    also: Vec<&'static str>,
}

impl Country {
    fn view(&self) -> CountryView {
        let place = |(name, zone): (&str, &str)| PlaceView {
            name: name.to_owned(),
            zone: zone.to_owned(),
        };
        let zones = match self.label {
            None => CountryZones::One {
                zone: self.zones[0].id.to_owned(),
            },
            Some(label) => CountryZones::Several {
                label: label.to_owned(),
                common: self
                    .zones
                    .iter()
                    .filter(|zone| zone.common)
                    .map(|zone| place((zone.name, zone.id)))
                    .collect(),
                places: self.places.iter().copied().map(place).collect(),
            },
        };
        CountryView {
            code: self.code.to_owned(),
            name: self.name.to_owned(),
            zones,
        }
    }

    fn zone_view(&self, id: &str) -> Option<ZoneView> {
        let zone = self
            .zones
            .iter()
            .find(|zone| zone.id == id || zone.also.contains(&id))?;
        let mut places = self.places.iter().filter(|(_, of)| *of == zone.id);
        let place = match (places.next(), places.next()) {
            (Some((name, _)), None) if !zone.common => name,
            _ => zone.name,
        };
        Some(ZoneView {
            country: self.code.to_owned(),
            name: zone.name.to_owned(),
            place: place.to_owned(),
        })
    }
}

mod helpers {
    use super::*;

    /// The countries of a table such as `TABLE`. Panics on a line it can't
    /// read, as the table is ours, and a test reads it all.
    pub(super) fn parse(table: &'static str) -> Vec<Country> {
        let mut countries = Vec::<Country>::new();
        let lines = table.lines().filter(|line| !line.starts_with('#'));
        for line in lines {
            let fields = line.split('\t').collect::<Vec<_>>();
            let (code, name, label) = match fields[..] {
                ["", kind, ref rest @ ..] => {
                    let country = countries.last_mut().expect("No country");
                    country.add(kind, rest);
                    continue;
                }
                [code, name] => (code, name, None),
                [code, name, label] => (code, name, Some(label)),
                _ => panic!("Not a country: {line}"),
            };
            countries.push(Country {
                code,
                name,
                label,
                zones: Vec::new(),
                places: Vec::new(),
            });
        }
        countries
    }

    impl Country {
        fn add(&mut self, kind: &str, fields: &[&'static str]) {
            match (kind, fields) {
                ("zone" | "common", [id, name, also @ ..]) =>
                    self.zones.push(Zone {
                        id,
                        name,
                        common: kind == "common",
                        also: also
                            .iter()
                            .flat_map(|also| also.split(' '))
                            .collect(),
                    }),
                ("place", [zone, name]) => self.places.push((name, zone)),
                _ => panic!("Not a zone or a place: {kind} {fields:?}"),
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test {
    use std::collections::BTreeSet;

    use jiff::{
        Timestamp, ToSpan,
        tz::{Offset, TimeZone},
    };

    use super::*;

    /// The offsets of `zone` each week for two years from 2026-12-16.
    fn clocks(zone: &str) -> Vec<Offset> {
        let tz = TimeZone::get(zone).unwrap();
        let start = "2026-12-16T12:00:00Z".parse::<Timestamp>().unwrap();
        (0..104)
            .map(|week| start + (week * 7 * 24).hours())
            .map(|at| tz.to_offset(at))
            .collect()
    }

    #[test]
    fn the_table_fits_the_time_zone_database() {
        let mut codes = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for country in COUNTRIES.iter() {
            let name = country.name;
            assert!(codes.insert(country.code), "{name} is there twice");

            // Every zone exists, in one country, and the zones said to agree
            // do.
            for zone in &country.zones {
                let clocks = self::clocks(zone.id);
                assert!(seen.insert(zone.id), "{} is there twice", zone.id);
                for also in &zone.also {
                    assert!(seen.insert(also), "{also} is there twice");
                    assert_eq!(self::clocks(also), clocks, "{also}");
                }
            }

            // Only a country whose clocks differ asks for a place, and its
            // places reach each of its zones.
            let clocks = country.zones.iter().map(|zone| clocks(zone.id));
            let differ = clocks.collect::<BTreeSet<_>>().len() > 1;
            assert_eq!(country.label.is_some(), differ, "{name}");
            if !differ {
                assert_eq!(country.zones.len(), 1, "{name}");
                assert!(country.places.is_empty(), "{name}");
                continue;
            }
            let zones = country.zones.iter().map(|zone| zone.id);
            let placed = country.places.iter().map(|(_, zone)| *zone);
            assert_eq!(
                placed.collect::<BTreeSet<_>>(),
                zones.collect::<BTreeSet<_>>(),
                "{name}",
            );
            let common = country.zones.iter().filter(|zone| zone.common);
            let names = common
                .map(|zone| zone.name)
                .chain(country.places.iter().map(|(name, _)| *name))
                .collect::<Vec<_>>();
            let distinct = names.iter().collect::<BTreeSet<_>>().len();
            assert_eq!(distinct, names.len(), "{name}");
        }

        // A device's zone has a country, unless it is of none.
        let missing = jiff::tz::db()
            .available()
            .map(|zone| zone.as_str().to_owned())
            .filter(|zone| {
                zone.contains('/')
                    && !zone.starts_with("Etc/")
                    && !seen.contains(zone.as_str())
            })
            .collect::<Vec<_>>();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn a_zone_says_its_country_and_place() {
        let view = |zone| {
            let view = zone_view(zone)?;
            Some([view.country, view.name, view.place])
        };
        let said = |zone, words: [&str; 3]| {
            assert_eq!(view(zone), Some(words.map(str::to_owned)), "{zone}");
        };
        // A zone of many states says its name, and one of a single state that.
        said("America/Chicago", ["US", "Central Time", "Central Time"]);
        said(
            "America/Phoenix",
            ["US", "Mountain Standard Time", "Arizona"],
        );
        said("America/Detroit", ["US", "Eastern Time", "Eastern Time"]);
        said(
            "Atlantic/Canary",
            ["ES", "Western European Time", "Canary Islands"],
        );
        // An older name, as some devices still say.
        let india = "India Standard Time";
        said("Asia/Calcutta", ["IN", india, india]);
        assert_eq!(view("UTC"), None);
        assert_eq!(view("Nowhere/Here"), None);
    }
}
