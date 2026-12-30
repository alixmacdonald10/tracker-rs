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

/// A direction on the sky, in degrees, in the frame of the plate solution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyPosition {
    pub ra_deg: f64,
    pub dec_deg: f64,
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
    #[allow(clippy::float_cmp)] // The default pole is written as this exact number.
    pub(crate) fn from_header(header: &FitsHeader) -> Result<Self, ImageError> {
        let distorted = match (
            header::text(header, "CTYPE1")?,
            header::text(header, "CTYPE2")?,
        ) {
            ("RA---TAN", "DEC--TAN") => false,
            ("RA---TPV", "DEC--TPV") => true,
            _ => return Err(ImageError::UnsupportedProjection),
        };
        // The formulae below hold only for the default pole.
        if header::optional_number(header, "LONPOLE")?.is_some_and(|pole| pole != 180.0) {
            return Err(ImageError::UnsupportedProjection);
        }

        // astropy, which wrote the reference answers, applies `PV` cards to a plain tangent
        // plane in some cases and not in others. Refuse to guess.
        if !distorted && (0..=LAST_TERM).any(|index| has_term(header, index)) {
            return Err(ImageError::UnsupportedProjection);
        }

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
            return Err(ImageError::MissingKeyword("CD1_1"));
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
