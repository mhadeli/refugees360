use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{db::Database, error::AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CountryInfo {
    pub iso3: String,
    pub code: String,
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
}

/// Built-in ISO3 country directory with geographic centroids (lat, lon) for instant resolution & flow mapping.
pub const BUILTIN_COUNTRIES: &[(&str, &str, &str, &str, f64, f64)] = &[
    // Middle East & North Africa
    ("SYR", "SYR", "Syrian Arab Republic", "MENA", 34.80, 38.99),
    ("TUR", "TUR", "Türkiye", "Europe", 38.96, 35.24),
    ("LBN", "LBN", "Lebanon", "MENA", 33.85, 35.86),
    ("JOR", "JOR", "Jordan", "MENA", 30.59, 36.24),
    ("IRQ", "IRQ", "Iraq", "MENA", 33.22, 43.68),
    ("EGY", "EGY", "Egypt", "MENA", 26.82, 30.80),
    ("YEM", "YEM", "Yemen", "MENA", 15.55, 48.52),
    ("PSE", "PSE", "State of Palestine", "MENA", 31.95, 35.23),
    ("ISR", "ISR", "Israel", "MENA", 31.05, 34.85),
    ("LBY", "LBY", "Libya", "MENA", 26.34, 17.23),
    ("TUN", "TUN", "Tunisia", "MENA", 33.89, 9.54),
    ("DZA", "DZA", "Algeria", "MENA", 28.03, 1.66),
    ("MAR", "MAR", "Morocco", "MENA", 31.79, -7.09),
    ("SAU", "SAU", "Saudi Arabia", "MENA", 23.89, 45.08),
    ("ARE", "ARE", "United Arab Emirates", "MENA", 23.42, 53.85),
    ("QAT", "QAT", "Qatar", "MENA", 25.35, 51.18),
    ("KWT", "KWT", "Kuwait", "MENA", 29.31, 47.48),
    ("MRT", "MRT", "Mauritania", "MENA", 21.01, -10.94),
    // Sub-Saharan Africa
    ("SDN", "SDN", "Sudan", "Africa", 12.86, 30.22),
    ("SSD", "SSD", "South Sudan", "Africa", 6.88, 31.31),
    ("TCD", "TCD", "Chad", "Africa", 15.45, 18.73),
    ("ETH", "ETH", "Ethiopia", "Africa", 9.15, 40.49),
    ("SOM", "SOM", "Somalia", "Africa", 5.15, 46.20),
    ("ERI", "ERI", "Eritrea", "Africa", 15.18, 39.78),
    ("KEN", "KEN", "Kenya", "Africa", -0.02, 37.91),
    ("UGA", "UGA", "Uganda", "Africa", 1.37, 32.29),
    ("COD", "COD", "Democratic Republic of the Congo", "Africa", -4.04, 21.76),
    ("COG", "COG", "Congo", "Africa", -0.23, 15.83),
    ("CAF", "CAF", "Central African Republic", "Africa", 6.61, 20.94),
    ("CMR", "CMR", "Cameroon", "Africa", 7.37, 12.35),
    ("NGA", "NGA", "Nigeria", "Africa", 9.08, 8.68),
    ("NER", "NER", "Niger", "Africa", 17.61, 8.08),
    ("MLI", "MLI", "Mali", "Africa", 17.57, -4.00),
    ("BFA", "BFA", "Burkina Faso", "Africa", 12.24, -1.56),
    ("RWA", "RWA", "Rwanda", "Africa", -1.94, 29.87),
    ("BDI", "BDI", "Burundi", "Africa", -3.37, 29.92),
    ("TZA", "TZA", "United Republic of Tanzania", "Africa", -6.37, 34.89),
    ("ZAF", "ZAF", "South Africa", "Africa", -30.56, 22.94),
    ("MOZ", "MOZ", "Mozambique", "Africa", -18.67, 35.53),
    ("MWI", "MWI", "Malawi", "Africa", -13.25, 34.30),
    ("ZMB", "ZMB", "Zambia", "Africa", -13.13, 27.85),
    ("ZWE", "ZWE", "Zimbabwe", "Africa", -19.02, 29.15),
    ("AGO", "AGO", "Angola", "Africa", -11.20, 17.87),
    ("SEN", "SEN", "Senegal", "Africa", 14.50, -14.45),
    ("CIV", "CIV", "Côte d'Ivoire", "Africa", 7.54, -5.55),
    ("GHA", "GHA", "Ghana", "Africa", 7.95, -1.02),
    ("DJI", "DJI", "Djibouti", "Africa", 11.83, 42.59),
    ("BEN", "BEN", "Benin", "Africa", 9.31, 2.32),
    ("TGO", "TGO", "Togo", "Africa", 8.62, 0.82),
    ("GIN", "GIN", "Guinea", "Africa", 9.95, -9.70),
    ("SLE", "SLE", "Sierra Leone", "Africa", 8.46, -11.78),
    ("LBR", "LBR", "Liberia", "Africa", 6.43, -9.43),
    ("NAM", "NAM", "Namibia", "Africa", -22.96, 18.49),
    ("BWA", "BWA", "Botswana", "Africa", -22.33, 24.68),
    // Europe
    ("UKR", "UKR", "Ukraine", "Europe", 48.38, 31.17),
    ("RUS", "RUS", "Russian Federation", "Europe", 61.52, 105.32),
    ("DEU", "DEU", "Germany", "Europe", 51.17, 10.45),
    ("POL", "POL", "Poland", "Europe", 51.92, 19.15),
    ("FRA", "FRA", "France", "Europe", 46.23, 2.21),
    ("GBR", "GBR", "United Kingdom", "Europe", 55.38, -3.44),
    ("ITA", "ITA", "Italy", "Europe", 41.87, 12.57),
    ("ESP", "ESP", "Spain", "Europe", 40.46, -3.75),
    ("NLD", "NLD", "Netherlands", "Europe", 52.13, 5.29),
    ("BEL", "BEL", "Belgium", "Europe", 50.50, 4.47),
    ("SWE", "SWE", "Sweden", "Europe", 60.13, 18.64),
    ("NOR", "NOR", "Norway", "Europe", 60.47, 8.47),
    ("DNK", "DNK", "Denmark", "Europe", 56.26, 9.50),
    ("FIN", "FIN", "Finland", "Europe", 61.92, 25.75),
    ("CHE", "CHE", "Switzerland", "Europe", 46.82, 8.23),
    ("AUT", "AUT", "Austria", "Europe", 47.52, 14.55),
    ("CZE", "CZE", "Czechia", "Europe", 49.82, 15.47),
    ("SVK", "SVK", "Slovakia", "Europe", 48.67, 19.70),
    ("HUN", "HUN", "Hungary", "Europe", 47.16, 19.50),
    ("ROU", "ROU", "Romania", "Europe", 45.94, 24.97),
    ("BGR", "BGR", "Bulgaria", "Europe", 42.73, 25.49),
    ("GRC", "GRC", "Greece", "Europe", 39.07, 21.82),
    ("MDA", "MDA", "Republic of Moldova", "Europe", 47.41, 28.37),
    ("BLR", "BLR", "Belarus", "Europe", 53.71, 27.95),
    ("IRL", "IRL", "Ireland", "Europe", 53.14, -7.69),
    ("PRT", "PRT", "Portugal", "Europe", 39.40, -8.22),
    ("SRB", "SRB", "Serbia", "Europe", 44.02, 21.01),
    ("HRV", "HRV", "Croatia", "Europe", 45.10, 15.20),
    ("SVN", "SVN", "Slovenia", "Europe", 46.15, 14.99),
    ("BIH", "BIH", "Bosnia and Herzegovina", "Europe", 43.92, 17.68),
    ("LTU", "LTU", "Lithuania", "Europe", 55.17, 23.88),
    ("LVA", "LVA", "Latvia", "Europe", 56.88, 24.60),
    ("EST", "EST", "Estonia", "Europe", 58.60, 25.01),
    ("CYP", "CYP", "Cyprus", "Europe", 35.13, 33.43),
    ("ARM", "ARM", "Armenia", "Europe", 40.07, 45.04),
    ("AZE", "AZE", "Azerbaijan", "Europe", 40.14, 47.58),
    ("GEO", "GEO", "Georgia", "Europe", 42.32, 43.36),
    // Asia & Pacific
    ("AFG", "AFG", "Afghanistan", "Asia-Pacific", 33.94, 67.71),
    ("IRN", "IRN", "Iran (Islamic Republic of)", "Asia-Pacific", 32.43, 53.69),
    ("PAK", "PAK", "Pakistan", "Asia-Pacific", 30.38, 69.35),
    ("MMR", "MMR", "Myanmar", "Asia-Pacific", 21.92, 95.96),
    ("BGD", "BGD", "Bangladesh", "Asia-Pacific", 23.68, 90.36),
    ("IND", "IND", "India", "Asia-Pacific", 20.59, 78.96),
    ("THA", "THA", "Thailand", "Asia-Pacific", 15.87, 100.99),
    ("MYS", "MYS", "Malaysia", "Asia-Pacific", 4.21, 101.98),
    ("IDN", "IDN", "Indonesia", "Asia-Pacific", -0.79, 113.92),
    ("CHN", "CHN", "China", "Asia-Pacific", 35.86, 104.20),
    ("JPN", "JPN", "Japan", "Asia-Pacific", 36.20, 138.25),
    ("KOR", "KOR", "Republic of Korea", "Asia-Pacific", 35.91, 127.77),
    ("AUS", "AUS", "Australia", "Asia-Pacific", -25.27, 133.78),
    ("NZL", "NZL", "New Zealand", "Asia-Pacific", -40.90, 174.89),
    ("PHL", "PHL", "Philippines", "Asia-Pacific", 12.88, 121.77),
    ("VNM", "VNM", "Viet Nam", "Asia-Pacific", 14.06, 108.28),
    ("KHM", "KHM", "Cambodia", "Asia-Pacific", 12.57, 104.99),
    ("LKA", "LKA", "Sri Lanka", "Asia-Pacific", 7.87, 80.77),
    ("NPL", "NPL", "Nepal", "Asia-Pacific", 28.39, 84.12),
    ("KAZ", "KAZ", "Kazakhstan", "Asia-Pacific", 48.02, 66.92),
    ("UZB", "UZB", "Uzbekistan", "Asia-Pacific", 41.38, 64.59),
    ("TJK", "TJK", "Tajikistan", "Asia-Pacific", 38.86, 71.28),
    ("KGZ", "KGZ", "Kyrgyzstan", "Asia-Pacific", 41.20, 74.77),
    // Americas
    ("USA", "USA", "United States of America", "Americas", 37.09, -95.71),
    ("CAN", "CAN", "Canada", "Americas", 56.13, -106.35),
    ("MEX", "MEX", "Mexico", "Americas", 23.63, -102.55),
    ("VEN", "VEN", "Venezuela (Bolivarian Republic of)", "Americas", 6.42, -66.59),
    ("COL", "COL", "Colombia", "Americas", 4.57, -74.30),
    ("PER", "PER", "Peru", "Americas", -9.19, -75.02),
    ("ECU", "ECU", "Ecuador", "Americas", -1.83, -78.18),
    ("BRA", "BRA", "Brazil", "Americas", -14.24, -51.93),
    ("CHL", "CHL", "Chile", "Americas", -35.68, -71.54),
    ("ARG", "ARG", "Argentina", "Americas", -38.42, -63.62),
    ("HTI", "HTI", "Haiti", "Americas", 18.97, -72.29),
    ("CUB", "CUB", "Cuba", "Americas", 21.52, -77.78),
    ("NIC", "NIC", "Nicaragua", "Americas", 12.87, -85.21),
    ("HND", "HND", "Honduras", "Americas", 15.20, -86.24),
    ("GTM", "GTM", "Guatemala", "Americas", 15.78, -90.23),
    ("SLV", "SLV", "El Salvador", "Americas", 13.79, -88.90),
    ("CRI", "CRI", "Costa Rica", "Americas", 9.75, -83.75),
    ("PAN", "PAN", "Panama", "Americas", 8.54, -80.78),
    ("DOM", "DOM", "Dominican Republic", "Americas", 18.74, -70.16),
    ("TTO", "TTO", "Trinidad and Tobago", "Americas", 10.69, -61.22),
    ("BOL", "BOL", "Bolivia", "Americas", -16.29, -63.59),
    ("PRY", "PRY", "Paraguay", "Americas", -23.44, -58.44),
    ("URY", "URY", "Uruguay", "Americas", -32.52, -55.77),
];

const ALIASES: &[(&str, &str)] = &[
    ("syria", "SYR"),
    ("turkey", "TUR"),
    ("turkiye", "TUR"),
    ("türkiye", "TUR"),
    ("uk", "GBR"),
    ("united kingdom", "GBR"),
    ("britain", "GBR"),
    ("england", "GBR"),
    ("us", "USA"),
    ("usa", "USA"),
    ("united states", "USA"),
    ("america", "USA"),
    ("drc", "COD"),
    ("dr congo", "COD"),
    ("congo kinshasa", "COD"),
    ("democratic republic of congo", "COD"),
    ("car", "CAF"),
    ("central african republic", "CAF"),
    ("iran", "IRN"),
    ("venezuela", "VEN"),
    ("russia", "RUS"),
    ("palestine", "PSE"),
    ("gaza", "PSE"),
    ("west bank", "PSE"),
    ("south korea", "KOR"),
    ("vietnam", "VNM"),
    ("moldova", "MDA"),
    ("czech republic", "CZE"),
    ("czechia", "CZE"),
    ("burma", "MMR"),
    ("myanmar", "MMR"),
    ("ivory coast", "CIV"),
    ("cote d'ivoire", "CIV"),
    ("tanzania", "TZA"),
    ("uae", "ARE"),
    ("holland", "NLD"),
    ("netherlands", "NLD"),
    ("south sudan", "SSD"),
    ("sudan", "SDN"),
    ("ukraine", "UKR"),
];

impl Database {
    pub async fn seed_builtin_countries(&self) -> AppResult<()> {
        for &(iso3, code, name, region, lat, lon) in BUILTIN_COUNTRIES {
            sqlx::query(
                "INSERT OR IGNORE INTO countries (iso3, code, name, region, lat, lon)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .bind(iso3)
            .bind(code)
            .bind(name)
            .bind(region)
            .bind(lat)
            .bind(lon)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    pub async fn resolve_country(&self, query: &str) -> AppResult<Vec<CountryInfo>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(vec![]);
        }
        let lower = trimmed.to_lowercase();

        // 1. Direct alias match
        if let Some((_, iso)) = ALIASES.iter().find(|(alias, _)| *alias == lower) {
            if let Some(c) = self.get_country_by_iso3(iso).await? {
                return Ok(vec![c]);
            }
        }

        // 2. Direct ISO3 match
        let upper = trimmed.to_uppercase();
        if upper.len() == 3 {
            if let Some(c) = self.get_country_by_iso3(&upper).await? {
                return Ok(vec![c]);
            }
        }

        // 3. Substring match on name or region
        let pattern = format!("%{lower}%");
        let rows = sqlx::query(
            "SELECT iso3, code, name, COALESCE(region, '') as region, COALESCE(lat, 0.0) as lat, COALESCE(lon, 0.0) as lon
             FROM countries
             WHERE lower(name) LIKE ?1 OR lower(iso3) = ?2 OR lower(region) LIKE ?1
             ORDER BY CASE WHEN lower(name) = ?2 THEN 0 WHEN lower(name) LIKE ?3 THEN 1 ELSE 2 END, name ASC
             LIMIT 10",
        )
        .bind(&pattern)
        .bind(&lower)
        .bind(format!("{lower}%"))
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| CountryInfo {
                iso3: r.get("iso3"),
                code: r.get("code"),
                name: r.get("name"),
                region: r.get("region"),
                lat: r.get("lat"),
                lon: r.get("lon"),
            })
            .collect())
    }

    pub async fn get_country_by_iso3(&self, iso3: &str) -> AppResult<Option<CountryInfo>> {
        let upper = iso3.trim().to_uppercase();
        let row = sqlx::query(
            "SELECT iso3, code, name, COALESCE(region, '') as region, COALESCE(lat, 0.0) as lat, COALESCE(lon, 0.0) as lon
             FROM countries WHERE iso3 = ?1",
        )
        .bind(&upper)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| CountryInfo {
            iso3: r.get("iso3"),
            code: r.get("code"),
            name: r.get("name"),
            region: r.get("region"),
            lat: r.get("lat"),
            lon: r.get("lon"),
        }))
    }
}

/// Fast synchronous lookup for map coordinates [lon, lat] (ECharts Geo uses [lon, lat]).
pub fn coords_for_iso3(iso3: &str) -> Option<[f64; 2]> {
    let upper = iso3.trim().to_uppercase();
    BUILTIN_COUNTRIES
        .iter()
        .find(|c| c.0 == upper)
        .map(|c| [c.5, c.4])
}

pub fn name_for_iso3(iso3: &str) -> Option<&'static str> {
    let upper = iso3.trim().to_uppercase();
    BUILTIN_COUNTRIES
        .iter()
        .find(|c| c.0 == upper)
        .map(|c| c.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn resolves_aliases_and_iso3() {
        let db = Database::connect("sqlite::memory:").await.unwrap();
        let syria = db.resolve_country("Syria").await.unwrap();
        assert_eq!(syria[0].iso3, "SYR");

        let drc = db.resolve_country("DRC").await.unwrap();
        assert_eq!(drc[0].iso3, "COD");

        let uk = db.resolve_country("UK").await.unwrap();
        assert_eq!(uk[0].iso3, "GBR");

        assert!(coords_for_iso3("SDN").is_some());
    }
}
