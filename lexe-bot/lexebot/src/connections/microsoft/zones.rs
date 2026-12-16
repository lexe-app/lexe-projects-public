//! CLDR's table of Windows time zones and the IANA zones each maps to,
//! which Graph's event times name: an event's `originalStartTimeZone` is
//! often a Windows zone, and Graph's pages promise those, but not every IANA
//! one (`resources/datetimetimezone`). Generated from CLDR release 49's
//! `common/supplemental/windowsZones.xml`, whose `mapTimezones` has
//! `otherVersion="7e11800"` and `typeVersion="2021a"`:
//! <https://github.com/unicode-org/cldr/blob/release-49/common/supplemental/windowsZones.xml>
//!
//! CLDR names some zones by an IANA name that is now a link, such as
//! Asia/Calcutta for Asia/Kolkata. Both directions translate those through
//! `RENAMED`, so a device's modern name maps and a Windows zone reads as
//! one; the bundled database knows both.

/// Each Windows zone, and the IANA zones it maps to, each once: first its
/// territory `001` one, which CLDR maps it to anywhere, then its others in
/// CLDR's order.
const ZONES: &[(&str, &str)] = &[
    ("Dateline Standard Time", "Etc/GMT+12"),
    (
        "UTC-11",
        "Etc/GMT+11 Pacific/Pago_Pago Pacific/Niue Pacific/Midway",
    ),
    ("Aleutian Standard Time", "America/Adak"),
    (
        "Hawaiian Standard Time",
        "Pacific/Honolulu Pacific/Rarotonga Pacific/Tahiti Etc/GMT+10",
    ),
    ("Marquesas Standard Time", "Pacific/Marquesas"),
    (
        "Alaskan Standard Time",
        "America/Anchorage America/Juneau America/Metlakatla America/Nome \
         America/Sitka America/Yakutat",
    ),
    ("UTC-09", "Etc/GMT+9 Pacific/Gambier"),
    ("Pacific Standard Time (Mexico)", "America/Tijuana"),
    ("UTC-08", "Etc/GMT+8 Pacific/Pitcairn"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    (
        "US Mountain Standard Time",
        "America/Phoenix America/Creston America/Dawson_Creek \
         America/Fort_Nelson America/Hermosillo Etc/GMT+7",
    ),
    ("Mountain Standard Time (Mexico)", "America/Mazatlan"),
    (
        "Mountain Standard Time",
        "America/Denver America/Cambridge_Bay America/Ciudad_Juarez \
         America/Boise",
    ),
    ("British Columbia Standard Time", "America/Vancouver"),
    ("Yukon Standard Time", "America/Whitehorse America/Dawson"),
    ("Alberta Standard Time", "America/Edmonton America/Inuvik"),
    (
        "Central America Standard Time",
        "America/Guatemala America/Belize America/Costa_Rica Pacific/Galapagos \
         America/Tegucigalpa America/Managua America/El_Salvador Etc/GMT+6",
    ),
    (
        "Central Standard Time",
        "America/Chicago America/Rankin_Inlet America/Resolute \
         America/Matamoros America/Ojinaga America/Indiana/Knox \
         America/Indiana/Tell_City America/Menominee \
         America/North_Dakota/Beulah America/North_Dakota/Center \
         America/North_Dakota/New_Salem",
    ),
    ("Easter Island Standard Time", "Pacific/Easter"),
    (
        "Central Standard Time (Mexico)",
        "America/Mexico_City America/Bahia_Banderas America/Merida \
         America/Monterrey America/Chihuahua",
    ),
    (
        "Canada Central Standard Time",
        "America/Regina America/Swift_Current",
    ),
    ("Manitoba Standard Time", "America/Winnipeg"),
    (
        "SA Pacific Standard Time",
        "America/Bogota America/Rio_Branco America/Eirunepe \
         America/Coral_Harbour America/Guayaquil America/Jamaica \
         America/Cayman America/Panama America/Lima Etc/GMT+5",
    ),
    ("Eastern Standard Time (Mexico)", "America/Cancun"),
    (
        "Eastern Standard Time",
        "America/New_York America/Nassau America/Toronto America/Iqaluit \
         America/Detroit America/Indiana/Petersburg America/Indiana/Vincennes \
         America/Indiana/Winamac America/Kentucky/Monticello \
         America/Louisville",
    ),
    ("Haiti Standard Time", "America/Port-au-Prince"),
    ("Cuba Standard Time", "America/Havana"),
    (
        "US Eastern Standard Time",
        "America/Indianapolis America/Indiana/Marengo America/Indiana/Vevay",
    ),
    ("Turks And Caicos Standard Time", "America/Grand_Turk"),
    ("Paraguay Standard Time", "America/Asuncion"),
    (
        "Atlantic Standard Time",
        "America/Halifax Atlantic/Bermuda America/Glace_Bay America/Goose_Bay \
         America/Moncton America/Thule",
    ),
    ("Venezuela Standard Time", "America/Caracas"),
    (
        "Central Brazilian Standard Time",
        "America/Cuiaba America/Campo_Grande",
    ),
    (
        "SA Western Standard Time",
        "America/La_Paz America/Antigua America/Anguilla America/Aruba \
         America/Barbados America/St_Barthelemy America/Kralendijk \
         America/Manaus America/Boa_Vista America/Porto_Velho \
         America/Blanc-Sablon America/Curacao America/Dominica \
         America/Santo_Domingo America/Grenada America/Guadeloupe \
         America/Guyana America/St_Kitts America/St_Lucia America/Marigot \
         America/Martinique America/Montserrat America/Puerto_Rico \
         America/Lower_Princes America/Port_of_Spain America/St_Vincent \
         America/Tortola America/St_Thomas Etc/GMT+4",
    ),
    ("Pacific SA Standard Time", "America/Santiago"),
    ("Newfoundland Standard Time", "America/St_Johns"),
    ("Tocantins Standard Time", "America/Araguaina"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    (
        "SA Eastern Standard Time",
        "America/Cayenne Antarctica/Rothera Antarctica/Palmer \
         America/Fortaleza America/Belem America/Maceio America/Recife \
         America/Santarem Atlantic/Stanley America/Paramaribo Etc/GMT+3",
    ),
    (
        "Argentina Standard Time",
        "America/Buenos_Aires America/Argentina/La_Rioja \
         America/Argentina/Rio_Gallegos America/Argentina/Salta \
         America/Argentina/San_Juan America/Argentina/San_Luis \
         America/Argentina/Tucuman America/Argentina/Ushuaia America/Catamarca \
         America/Cordoba America/Jujuy America/Mendoza",
    ),
    ("Greenland Standard Time", "America/Godthab"),
    ("Montevideo Standard Time", "America/Montevideo"),
    (
        "Magallanes Standard Time",
        "America/Punta_Arenas America/Coyhaique",
    ),
    ("Saint Pierre Standard Time", "America/Miquelon"),
    ("Bahia Standard Time", "America/Bahia"),
    ("UTC-02", "Etc/GMT+2 America/Noronha Atlantic/South_Georgia"),
    (
        "Azores Standard Time",
        "Atlantic/Azores America/Scoresbysund",
    ),
    ("Cape Verde Standard Time", "Atlantic/Cape_Verde Etc/GMT+1"),
    ("UTC", "Etc/UTC Etc/GMT"),
    (
        "GMT Standard Time",
        "Europe/London Atlantic/Canary Atlantic/Faeroe Europe/Guernsey \
         Europe/Dublin Europe/Isle_of_Man Europe/Jersey Europe/Lisbon \
         Atlantic/Madeira",
    ),
    (
        "Greenwich Standard Time",
        "Atlantic/Reykjavik Africa/Ouagadougou Africa/Abidjan Africa/Accra \
         America/Danmarkshavn Africa/Banjul Africa/Conakry Africa/Bissau \
         Africa/Monrovia Africa/Bamako Africa/Nouakchott Atlantic/St_Helena \
         Africa/Freetown Africa/Dakar Africa/Lome",
    ),
    ("Sao Tome Standard Time", "Africa/Sao_Tome"),
    ("Morocco Standard Time", "Africa/Casablanca Africa/El_Aaiun"),
    (
        "W. Europe Standard Time",
        "Europe/Berlin Europe/Andorra Europe/Vienna Europe/Zurich \
         Europe/Busingen Europe/Gibraltar Europe/Rome Europe/Vaduz \
         Europe/Luxembourg Europe/Monaco Europe/Malta Europe/Amsterdam \
         Europe/Oslo Europe/Stockholm Arctic/Longyearbyen Europe/San_Marino \
         Europe/Vatican",
    ),
    (
        "Central Europe Standard Time",
        "Europe/Budapest Europe/Tirane Europe/Prague Europe/Podgorica \
         Europe/Belgrade Europe/Ljubljana Europe/Bratislava",
    ),
    (
        "Romance Standard Time",
        "Europe/Paris Europe/Brussels Europe/Copenhagen Europe/Madrid \
         Africa/Ceuta",
    ),
    (
        "Central European Standard Time",
        "Europe/Warsaw Europe/Sarajevo Europe/Zagreb Europe/Skopje",
    ),
    (
        "W. Central Africa Standard Time",
        "Africa/Lagos Africa/Luanda Africa/Porto-Novo Africa/Kinshasa \
         Africa/Bangui Africa/Brazzaville Africa/Douala Africa/Algiers \
         Africa/Libreville Africa/Malabo Africa/Niamey Africa/Ndjamena \
         Africa/Tunis Etc/GMT-1",
    ),
    ("Jordan Standard Time", "Asia/Amman"),
    (
        "GTB Standard Time",
        "Europe/Bucharest Asia/Nicosia Asia/Famagusta Europe/Athens",
    ),
    ("Middle East Standard Time", "Asia/Beirut"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("Syria Standard Time", "Asia/Damascus"),
    ("West Bank Standard Time", "Asia/Hebron Asia/Gaza"),
    (
        "South Africa Standard Time",
        "Africa/Johannesburg Africa/Bujumbura Africa/Gaborone \
         Africa/Lubumbashi Africa/Maseru Africa/Blantyre Africa/Maputo \
         Africa/Kigali Africa/Mbabane Africa/Lusaka Africa/Harare Etc/GMT-2",
    ),
    (
        "FLE Standard Time",
        "Europe/Kiev Europe/Mariehamn Europe/Sofia Europe/Tallinn \
         Europe/Helsinki Europe/Vilnius Europe/Riga",
    ),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("South Sudan Standard Time", "Africa/Juba"),
    ("Kaliningrad Standard Time", "Europe/Kaliningrad"),
    ("Sudan Standard Time", "Africa/Khartoum"),
    ("Libya Standard Time", "Africa/Tripoli"),
    ("Namibia Standard Time", "Africa/Windhoek"),
    ("Arabic Standard Time", "Asia/Baghdad"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    (
        "Arab Standard Time",
        "Asia/Riyadh Asia/Bahrain Asia/Kuwait Asia/Qatar Asia/Aden",
    ),
    ("Belarus Standard Time", "Europe/Minsk"),
    (
        "Russian Standard Time",
        "Europe/Moscow Europe/Kirov Europe/Simferopol",
    ),
    (
        "E. Africa Standard Time",
        "Africa/Nairobi Antarctica/Syowa Africa/Djibouti Africa/Asmera \
         Africa/Addis_Ababa Indian/Comoro Indian/Antananarivo Africa/Mogadishu \
         Africa/Dar_es_Salaam Africa/Kampala Indian/Mayotte Etc/GMT-3",
    ),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Arabian Standard Time", "Asia/Dubai Asia/Muscat Etc/GMT-4"),
    (
        "Astrakhan Standard Time",
        "Europe/Astrakhan Europe/Ulyanovsk",
    ),
    ("Azerbaijan Standard Time", "Asia/Baku"),
    ("Russia Time Zone 3", "Europe/Samara"),
    (
        "Mauritius Standard Time",
        "Indian/Mauritius Indian/Reunion Indian/Mahe",
    ),
    ("Saratov Standard Time", "Europe/Saratov"),
    ("Georgian Standard Time", "Asia/Tbilisi"),
    ("Volgograd Standard Time", "Europe/Volgograd"),
    ("Caucasus Standard Time", "Asia/Yerevan"),
    ("Afghanistan Standard Time", "Asia/Kabul"),
    (
        "West Asia Standard Time",
        "Asia/Tashkent Antarctica/Mawson Asia/Oral Asia/Almaty Asia/Aqtau \
         Asia/Aqtobe Asia/Atyrau Asia/Qostanay Indian/Maldives \
         Indian/Kerguelen Asia/Dushanbe Asia/Ashgabat Asia/Samarkand Etc/GMT-5",
    ),
    ("Ekaterinburg Standard Time", "Asia/Yekaterinburg"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("Qyzylorda Standard Time", "Asia/Qyzylorda"),
    ("India Standard Time", "Asia/Calcutta"),
    ("Sri Lanka Standard Time", "Asia/Colombo"),
    ("Nepal Standard Time", "Asia/Katmandu"),
    (
        "Central Asia Standard Time",
        "Asia/Bishkek Antarctica/Vostok Asia/Urumqi Indian/Chagos Etc/GMT-6",
    ),
    ("Bangladesh Standard Time", "Asia/Dhaka Asia/Thimphu"),
    ("Omsk Standard Time", "Asia/Omsk"),
    ("Myanmar Standard Time", "Asia/Rangoon Indian/Cocos"),
    (
        "SE Asia Standard Time",
        "Asia/Bangkok Antarctica/Davis Indian/Christmas Asia/Jakarta \
         Asia/Pontianak Asia/Phnom_Penh Asia/Vientiane Asia/Saigon Etc/GMT-7",
    ),
    ("Altai Standard Time", "Asia/Barnaul"),
    ("W. Mongolia Standard Time", "Asia/Hovd"),
    (
        "North Asia Standard Time",
        "Asia/Krasnoyarsk Asia/Novokuznetsk",
    ),
    ("N. Central Asia Standard Time", "Asia/Novosibirsk"),
    ("Tomsk Standard Time", "Asia/Tomsk"),
    (
        "China Standard Time",
        "Asia/Shanghai Asia/Hong_Kong Asia/Macau",
    ),
    ("North Asia East Standard Time", "Asia/Irkutsk"),
    (
        "Singapore Standard Time",
        "Asia/Singapore Asia/Brunei Asia/Makassar Asia/Kuala_Lumpur \
         Asia/Kuching Asia/Manila Etc/GMT-8",
    ),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("Ulaanbaatar Standard Time", "Asia/Ulaanbaatar"),
    ("Aus Central W. Standard Time", "Australia/Eucla"),
    ("Transbaikal Standard Time", "Asia/Chita"),
    (
        "Tokyo Standard Time",
        "Asia/Tokyo Asia/Jayapura Pacific/Palau Asia/Dili Etc/GMT-9",
    ),
    ("North Korea Standard Time", "Asia/Pyongyang"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("Yakutsk Standard Time", "Asia/Yakutsk Asia/Khandyga"),
    (
        "Cen. Australia Standard Time",
        "Australia/Adelaide Australia/Broken_Hill",
    ),
    ("AUS Central Standard Time", "Australia/Darwin"),
    (
        "E. Australia Standard Time",
        "Australia/Brisbane Australia/Lindeman",
    ),
    (
        "AUS Eastern Standard Time",
        "Australia/Sydney Australia/Melbourne",
    ),
    (
        "West Pacific Standard Time",
        "Pacific/Port_Moresby Antarctica/DumontDUrville Pacific/Truk \
         Pacific/Guam Pacific/Saipan Etc/GMT-10",
    ),
    (
        "Tasmania Standard Time",
        "Australia/Hobart Antarctica/Macquarie",
    ),
    (
        "Vladivostok Standard Time",
        "Asia/Vladivostok Asia/Ust-Nera",
    ),
    ("Lord Howe Standard Time", "Australia/Lord_Howe"),
    ("Bougainville Standard Time", "Pacific/Bougainville"),
    ("Russia Time Zone 10", "Asia/Srednekolymsk"),
    ("Magadan Standard Time", "Asia/Magadan"),
    ("Norfolk Standard Time", "Pacific/Norfolk"),
    ("Sakhalin Standard Time", "Asia/Sakhalin"),
    (
        "Central Pacific Standard Time",
        "Pacific/Guadalcanal Antarctica/Casey Pacific/Ponape Pacific/Kosrae \
         Pacific/Noumea Pacific/Efate Etc/GMT-11",
    ),
    ("Russia Time Zone 11", "Asia/Kamchatka Asia/Anadyr"),
    (
        "New Zealand Standard Time",
        "Pacific/Auckland Antarctica/McMurdo",
    ),
    (
        "UTC+12",
        "Etc/GMT-12 Pacific/Tarawa Pacific/Majuro Pacific/Kwajalein \
         Pacific/Nauru Pacific/Funafuti Pacific/Wake Pacific/Wallis",
    ),
    ("Fiji Standard Time", "Pacific/Fiji"),
    ("Chatham Islands Standard Time", "Pacific/Chatham"),
    ("UTC+13", "Etc/GMT-13 Pacific/Enderbury Pacific/Fakaofo"),
    ("Tonga Standard Time", "Pacific/Tongatapu"),
    ("Samoa Standard Time", "Pacific/Apia"),
    (
        "Line Islands Standard Time",
        "Pacific/Kiritimati Etc/GMT-14",
    ),
];

/// IANA's current names of the zones that [`ZONES`] names by an older one,
/// as `(modern, CLDR's)`. Each pair is a link in tzdb 2026e's `backward`
/// file, or its `#=` comment, except America/Atikokan, which `backward`
/// links like America/Coral_Harbour to America/Panama, and which CLDR's
/// `common/bcp47/timezone.xml` names America/Coral_Harbour:
/// <https://github.com/eggert/tz/blob/2026e/backward>
const RENAMED: &[(&str, &str)] = &[
    ("Africa/Asmara", "Africa/Asmera"),
    ("America/Argentina/Buenos_Aires", "America/Buenos_Aires"),
    ("America/Argentina/Catamarca", "America/Catamarca"),
    ("America/Argentina/Cordoba", "America/Cordoba"),
    ("America/Argentina/Jujuy", "America/Jujuy"),
    ("America/Argentina/Mendoza", "America/Mendoza"),
    ("America/Atikokan", "America/Coral_Harbour"),
    ("America/Indiana/Indianapolis", "America/Indianapolis"),
    ("America/Kentucky/Louisville", "America/Louisville"),
    ("America/Nuuk", "America/Godthab"),
    ("Asia/Ho_Chi_Minh", "Asia/Saigon"),
    ("Asia/Kathmandu", "Asia/Katmandu"),
    ("Asia/Kolkata", "Asia/Calcutta"),
    ("Asia/Yangon", "Asia/Rangoon"),
    ("Atlantic/Faroe", "Atlantic/Faeroe"),
    ("Europe/Kyiv", "Europe/Kiev"),
    ("Pacific/Chuuk", "Pacific/Truk"),
    ("Pacific/Kanton", "Pacific/Enderbury"),
    ("Pacific/Pohnpei", "Pacific/Ponape"),
];

/// The IANA zone that Windows zone `windows` is, as CLDR's territory `001`
/// maps it, by its modern name.
pub fn iana(windows: &str) -> Option<&'static str> {
    let (_, names) = ZONES.iter().find(|(name, _)| *name == windows)?;
    let cldr = names.split(' ').next()?;
    let renamed = RENAMED.iter().find(|(_, old)| *old == cldr);
    Some(renamed.map_or(cldr, |&(modern, _)| modern))
}

/// The Windows zone that IANA zone `iana` maps to, if any does, by its
/// modern name or CLDR's.
pub fn windows(iana: &str) -> Option<&'static str> {
    let renamed = RENAMED.iter().find(|(modern, _)| *modern == iana);
    let iana = renamed.map_or(iana, |&(_, cldr)| cldr);
    let mut zones = ZONES.iter();
    let found = zones.find(|(_, names)| names.split(' ').any(|n| n == iana));
    found.map(|(windows, _)| *windows)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::connections::calendar::Zone;

    /// Each Windows zone maps to its territory 001 zone, and back; another
    /// IANA zone of it maps to it too.
    #[test]
    fn a_windows_zone_maps_both_ways() {
        let pacific = "Pacific Standard Time";
        assert_eq!(iana(pacific), Some("America/Los_Angeles"));
        assert_eq!(windows("America/Los_Angeles"), Some(pacific));
        assert_eq!(iana("Romance Standard Time"), Some("Europe/Paris"));
        assert_eq!(windows("Europe/Madrid"), Some("Romance Standard Time"));
        assert_eq!(iana("UTC"), Some("Etc/UTC"));
        assert_eq!(windows("Etc/UTC"), Some("UTC"));
        assert_eq!(
            (iana("Mars Standard Time"), windows("Mars/Olympus")),
            (None, None)
        );
    }

    /// The bundled database knows every IANA zone of the table, links
    /// included.
    #[test]
    fn every_zone_is_known() {
        for (windows, names) in ZONES {
            for name in names.split(' ') {
                assert!(Zone::get(name).is_some(), "{windows}: {name}");
            }
        }
    }

    /// A renamed zone maps by its modern name as by CLDR's, and no Windows
    /// zone reads as CLDR's name of one.
    #[test]
    fn a_renamed_zone_maps_both_ways() {
        for (modern, cldr) in RENAMED {
            assert!(Zone::get(modern).is_some(), "{modern}");
            let zone = windows(cldr).unwrap_or_else(|| panic!("{cldr}"));
            assert_eq!(windows(modern), Some(zone), "{modern}");
        }
        for (windows, _) in ZONES {
            let read = iana(windows).unwrap();
            let renamed = RENAMED.iter().find(|(_, cldr)| *cldr == read);
            assert_eq!(renamed, None, "{windows}");
        }
        assert_eq!(iana("India Standard Time"), Some("Asia/Kolkata"));
        assert_eq!(windows("Asia/Calcutta"), Some("India Standard Time"));
        assert_eq!(windows("Antarctica/Troll"), None);
    }
}
