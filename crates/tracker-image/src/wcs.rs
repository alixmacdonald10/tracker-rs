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

    /// The place of `self` on the plane that touches the sky at `origin`: degrees east and
    /// north. `None` when `self` is 90 degrees or more from `origin`.
    #[must_use]
    pub fn offset_from(self, origin: Self) -> Option<[f64; 2]> {
        let (dec, dec0) = (self.dec_deg.to_radians(), origin.dec_deg.to_radians());
        let ra = (self.ra_deg - origin.ra_deg).to_radians();
        let toward = dec0.sin() * dec.sin() + dec0.cos() * dec.cos() * ra.cos();
        // Rounding leaves a right angle a little above zero.
        (toward > 1e-6).then(|| {
            let east = dec.cos() * ra.sin() / toward;
            let north = (dec0.cos() * dec.sin() - dec0.sin() * dec.cos() * ra.cos()) / toward;
            [east.to_degrees(), north.to_degrees()]
        })
    }

    /// The position that is `offset`, in degrees east and north, from `self` on the plane that
    /// touches the sky at `self`.
    #[must_use]
    pub fn at_offset(self, offset: [f64; 2]) -> Self {
        let (sin_ra, cos_ra) = self.ra_deg.to_radians().sin_cos();
        let (sin_dec, cos_dec) = self.dec_deg.to_radians().sin_cos();
        let [east, north] = offset.map(f64::to_radians);
        // The direction of `self`, moved along the two directions of the plane.
        let x = cos_dec * cos_ra - east * sin_ra - north * sin_dec * cos_ra;
        let y = cos_dec * sin_ra + east * cos_ra - north * sin_dec * sin_ra;
        let z = sin_dec + north * cos_dec;
        Self {
            ra_deg: y.atan2(x).to_degrees().rem_euclid(360.0) % 360.0,
            dec_deg: z.atan2(x.hypot(y)).to_degrees(),
        }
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

    /// The pixel that maps to `sky`, or `None` when the search finds none.
    #[must_use]
    pub fn sky_to_pixel(&self, sky: SkyPosition) -> Option<[f64; 2]> {
        let mut pixel = self
            .reference_pixel
            .map(|counted_from_1| counted_from_1 - 1.0);
        // Newton's method. The mapping is close to straight, so a few steps are enough.
        for _ in 0..20 {
            let miss = self.pixel_to_sky(pixel[0], pixel[1]).offset_from(sky)?;
            let [[a, b], [c, d]] = self.scale_at(pixel, sky)?;
            let determinant = a * d - b * c;
            let step = [
                (d * miss[0] - b * miss[1]) / determinant,
                (a * miss[1] - c * miss[0]) / determinant,
            ];
            pixel = [pixel[0] - step[0], pixel[1] - step[1]];
            if step[0].hypot(step[1]) < 1e-6 {
                return Some(pixel);
            }
        }
        None
    }

    /// How far the sky position moves for one pixel at `pixel`, on the plane that touches the
    /// sky at `origin`. The rows are east and north in degrees. The columns are one pixel to
    /// the right and one row on.
    #[must_use]
    pub fn scale_at(&self, pixel: [f64; 2], origin: SkyPosition) -> Option<[[f64; 2]; 2]> {
        let [x, y] = pixel;
        let at = |x, y| self.pixel_to_sky(x, y).offset_from(origin);
        let (here, right, on) = (at(x, y)?, at(x + 1.0, y)?, at(x, y + 1.0)?);
        Some([
            [right[0] - here[0], on[0] - here[0]],
            [right[1] - here[1], on[1] - here[1]],
        ])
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

    #[rstest]
    #[case::same_place((10.0, 20.0), (10.0, 20.0), [0.0, 0.0])]
    #[case::north((10.0, 20.01), (10.0, 20.0), [0.0, 0.01])]
    #[case::south((10.0, 19.99), (10.0, 20.0), [0.0, -0.01])]
    #[case::east_across_zero((0.004, 0.0), (359.996, 0.0), [0.008, 0.0])]
    #[case::east_is_narrower_near_the_pole((10.02, 60.0), (10.0, 60.0), [0.01, 0.0])]
    fn offsets_on_the_tangent_plane(
        #[case] at: (f64, f64),
        #[case] origin: (f64, f64),
        #[case] east_north: [f64; 2],
    ) {
        let sky = |(ra_deg, dec_deg)| SkyPosition { ra_deg, dec_deg };
        let offset = sky(at).offset_from(sky(origin)).unwrap();
        for axis in 0..2 {
            assert!((offset[axis] - east_north[axis]).abs() < 1e-5, "{offset:?}");
        }
    }

    #[rstest]
    #[case::in_the_middle((150.0, 2.0), [0.0, 0.0])]
    #[case::north_and_east((150.0, 2.0), [0.4, 0.3])]
    #[case::across_zero_right_ascension((359.9, -30.0), [0.5, -0.2])]
    #[case::near_the_pole((10.0, 89.0), [-0.8, 0.9])]
    fn a_place_on_the_plane_is_a_sky_position(
        #[case] origin: (f64, f64),
        #[case] offset: [f64; 2],
    ) {
        let origin = SkyPosition {
            ra_deg: origin.0,
            dec_deg: origin.1,
        };

        let sky = origin.at_offset(offset);

        assert!((0.0..360.0).contains(&sky.ra_deg), "{sky:?}");
        let back = sky.offset_from(origin).unwrap();
        for axis in 0..2 {
            assert!((back[axis] - offset[axis]).abs() < 1e-9, "{sky:?} {back:?}");
        }
    }

    #[rstest]
    #[case::a_right_angle((100.0, 0.0))]
    #[case::the_far_side((190.0, 0.0))]
    fn there_is_no_offset_to_the_other_half_of_the_sky(#[case] (ra_deg, dec_deg): (f64, f64)) {
        let origin = SkyPosition {
            ra_deg: 10.0,
            dec_deg: 0.0,
        };
        assert!(
            SkyPosition { ra_deg, dec_deg }
                .offset_from(origin)
                .is_none()
        );
    }

    /// A turned and mirrored mapping, as a telescope gives, with made-up numbers.
    fn mapping(ra_deg: f64, dec_deg: f64) -> Wcs {
        let mut distortion = [NO_DISTORTION; 2];
        // A second-order term, so that the mapping is not a plain tangent plane.
        distortion[0][4] = 0.01;
        distortion[1][6] = -0.008;
        Wcs {
            reference_pixel: [500.0, 400.0],
            matrix: [[-0.0009, 0.0003], [0.0004, 0.0011]],
            reference_sky_rad: [ra_deg.to_radians(), f64::to_radians(dec_deg)],
            distortion,
        }
    }

    #[rstest]
    #[case::in_the_middle(150.0, 2.0, [499.0, 399.0])]
    #[case::in_a_corner(150.0, 2.0, [0.0, 0.0])]
    #[case::across_zero_right_ascension(0.01, 2.0, [999.0, 20.0])]
    #[case::near_the_pole(20.0, 88.0, [950.0, 790.0])]
    #[case::outside_the_image(150.0, -40.0, [-120.0, 900.0])]
    fn finds_the_pixel_of_a_sky_position(
        #[case] ra_deg: f64,
        #[case] dec_deg: f64,
        #[case] pixel: [f64; 2],
    ) {
        let wcs = mapping(ra_deg, dec_deg);
        let found = wcs
            .sky_to_pixel(wcs.pixel_to_sky(pixel[0], pixel[1]))
            .unwrap();
        for axis in 0..2 {
            assert!((found[axis] - pixel[axis]).abs() < 1e-4, "{found:?}");
        }
    }

    #[test]
    fn no_pixel_maps_to_the_other_side_of_the_sky() {
        let behind = SkyPosition {
            ra_deg: 330.0,
            dec_deg: -2.0,
        };
        assert!(mapping(150.0, 2.0).sky_to_pixel(behind).is_none());
    }
}
