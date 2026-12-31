//! The TAN and TPV pixel to sky mappings.

use crate::{
    ImageError,
    header::{self, FitsHeader},
};

/// The distortion terms that the mapping uses: up to the third order.
const TERMS: usize = 11;
/// The last distortion term that a TPV header can name.
const LAST_TERM: usize = 39;
const NO_DISTORTION: [f64; TERMS] = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
/// Cards with which astropy maps a pixel in another way: a second kind of matrix, and
/// distortion tables.
const UNREAD_CARDS: [&str; 10] = [
    "PC1_1", "PC1_2", "PC2_1", "PC2_2", "CPDIS1", "CPDIS2", "CQDIS1", "CQDIS2", "D2IMDIS1",
    "D2IMDIS2",
];

/// A direction on the sky, in degrees, in the frame of the plate solution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyPosition {
    pub ra_deg: f64,
    pub dec_deg: f64,
}

impl SkyPosition {
    /// The angle between the two positions, in degrees.
    #[must_use]
    pub fn separation_deg(self, other: Self) -> f64 {
        let (dec_a, dec_b) = (self.dec_deg.to_radians(), other.dec_deg.to_radians());
        let half_ra = ((self.ra_deg - other.ra_deg).to_radians() / 2.0).sin();
        let half_dec = ((dec_a - dec_b) / 2.0).sin();
        let haversine = half_dec * half_dec + dec_a.cos() * dec_b.cos() * half_ra * half_ra;
        // Rounding can take opposite directions just past 1.
        (2.0 * haversine.sqrt().min(1.0).asin()).to_degrees()
    }
}

/// The pixel to sky mapping of one image.
// shortcut: the private `TR` distortion cards of some TAN images are ignored, as astropy does.
// Check against catalogue stars if positions on those images are too rough.
#[derive(Debug, Clone, PartialEq)]
pub struct Wcs {
    reference_pixel: [f64; 2],
    matrix: [[f64; 2]; 2],
    reference_sky_rad: [f64; 2],
    distortion: [[f64; TERMS]; 2],
}

impl Wcs {
    pub(crate) fn from_header(header: &FitsHeader) -> Result<Self, ImageError> {
        let distorted = match (
            header::text(header, "CTYPE1")?,
            header::text(header, "CTYPE2")?,
        ) {
            ("RA---TAN", "DEC--TAN") => false,
            ("RA---TPV", "DEC--TPV") => true,
            _ => return Err(ImageError::UnsupportedProjection),
        };
        refuse_other_readings(header, distorted)?;

        let declination = header::number(header, "CRVAL2")?;
        // At +90 degrees the default pole changes, and the formulae below no longer hold.
        if !(-90.0..90.0).contains(&declination) {
            return Err(ImageError::BadKeyword("CRVAL2"));
        }

        let cell = |key| header::optional_number(header, key).map(|value| value.unwrap_or(0.0));
        let matrix = [
            [cell("CD1_1")?, cell("CD1_2")?],
            [cell("CD2_1")?, cell("CD2_2")?],
        ];
        if matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0] == 0.0 {
            let has_matrix = ["CD1_1", "CD1_2", "CD2_1", "CD2_2"]
                .iter()
                .any(|card| header.get(card).is_some());
            return Err(if has_matrix {
                ImageError::BadKeyword("CD1_1")
            } else {
                ImageError::MissingKeyword("CD1_1")
            });
        }

        Ok(Self {
            reference_pixel: [
                header::number(header, "CRPIX1")?,
                header::number(header, "CRPIX2")?,
            ],
            matrix,
            reference_sky_rad: [
                header::number(header, "CRVAL1")?.to_radians(),
                declination.to_radians(),
            ],
            distortion: if distorted {
                [distortion(header, 1)?, distortion(header, 2)?]
            } else {
                [NO_DISTORTION; 2]
            },
        })
    }

    /// The sky position of the pixel at column `x` and row `y`, counted from 0.
    #[must_use]
    pub fn pixel_to_sky(&self, x: f64, y: f64) -> SkyPosition {
        // FITS counts pixels from 1.
        let columns = x + 1.0 - self.reference_pixel[0];
        let rows = y + 1.0 - self.reference_pixel[1];
        let east = self.matrix[0][0] * columns + self.matrix[0][1] * rows;
        let north = self.matrix[1][0] * columns + self.matrix[1][1] * rows;
        // TPV gives the second axis the same polynomial with the arguments exchanged.
        let xi = polynomial(&self.distortion[0], east, north).to_radians();
        let eta = polynomial(&self.distortion[1], north, east).to_radians();

        let [ra0, dec0] = self.reference_sky_rad;
        let toward_equator = dec0.cos() - eta * dec0.sin();
        let ra = ra0 + xi.atan2(toward_equator);
        let dec = (dec0.sin() + eta * dec0.cos()).atan2(xi.hypot(toward_equator));
        SkyPosition {
            // `rem_euclid` can round a tiny negative angle up to 360.
            ra_deg: ra.to_degrees().rem_euclid(360.0) % 360.0,
            dec_deg: dec.to_degrees(),
        }
    }
}

/// Refuses a header that astropy, which writes the reference answers, maps in another way.
#[allow(clippy::float_cmp)] // The default pole is written as this exact number.
fn refuse_other_readings(header: &FitsHeader, distorted: bool) -> Result<(), ImageError> {
    // The mapping holds only for the default pole.
    if header::optional_number(header, "LONPOLE")?.is_some_and(|pole| pole != 180.0) {
        return Err(ImageError::UnsupportedProjection);
    }
    if UNREAD_CARDS.iter().any(|card| header.get(card).is_some()) {
        return Err(ImageError::UnsupportedProjection);
    }
    if distorted {
        // astropy takes an absent straight-line term as 0, and the TPV mapping here takes 1.
        for term in ["PV1_1", "PV2_1"] {
            if header.get(term).is_none() {
                return Err(ImageError::MissingKeyword(term));
            }
        }
    } else {
        // On a plain tangent plane astropy applies SIP cards, and in some cases `PV` cards.
        let sip = ["A_ORDER", "B_ORDER"]
            .iter()
            .any(|card| header.get(card).is_some());
        if sip || (0..=LAST_TERM).any(|index| has_term(header, index)) {
            return Err(ImageError::UnsupportedProjection);
        }
    }
    for unit in ["CUNIT1", "CUNIT2"] {
        if header.get(unit).is_some() && header::text(header, unit)? != "deg" {
            return Err(ImageError::BadKeyword(unit));
        }
    }
    Ok(())
}

fn polynomial(terms: &[f64; TERMS], p: f64, q: f64) -> f64 {
    let r = p.hypot(q);
    let powers = [
        1.0,
        p,
        q,
        r,
        p * p,
        p * q,
        q * q,
        p * p * p,
        p * p * q,
        p * q * q,
        q * q * q,
    ];
    terms
        .iter()
        .zip(powers)
        .map(|(term, power)| term * power)
        .sum()
}

fn has_term(header: &FitsHeader, index: usize) -> bool {
    [1, 2]
        .iter()
        .any(|axis| header.get(&format!("PV{axis}_{index}")).is_some())
}

/// The `PV` terms of one axis. A card that is absent keeps its default.
fn distortion(header: &FitsHeader, axis: u8) -> Result<[f64; TERMS], ImageError> {
    let mut terms = NO_DISTORTION;
    for index in 0..=LAST_TERM {
        let Some(card) = header.get(&format!("PV{axis}_{index}")) else {
            continue;
        };
        let value = header::as_number(card).ok_or(ImageError::UnsupportedProjection)?;
        match terms.get_mut(index) {
            Some(term) => *term = value,
            None if value == 0.0 => {}
            None => return Err(ImageError::UnsupportedProjection),
        }
    }
    Ok(terms)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::same_place((10.0, 20.0), (10.0, 20.0), 0.0)]
    #[case::along_the_equator((0.0, 0.0), (90.0, 0.0), 90.0)]
    #[case::across_zero_right_ascension((359.5, 0.0), (0.5, 0.0), 1.0)]
    #[case::over_the_pole((0.0, 89.0), (180.0, 89.0), 2.0)]
    #[case::right_ascension_is_narrower_near_the_pole((0.0, 60.0), (0.02, 60.0), 0.01)]
    #[case::opposite_directions((0.0, 0.0), (180.0, 0.0), 180.0)]
    #[case::opposite_directions_off_the_equator((12.0, 37.0), (192.0, -37.0), 180.0)]
    fn separation(#[case] a: (f64, f64), #[case] b: (f64, f64), #[case] degrees: f64) {
        let at = |(ra_deg, dec_deg)| SkyPosition { ra_deg, dec_deg };
        // Rounding in the haversine is largest for opposite directions.
        assert!((at(a).separation_deg(at(b)) - degrees).abs() < 1e-5);
    }
}
