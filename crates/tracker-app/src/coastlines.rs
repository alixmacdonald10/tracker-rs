//! The coastlines of the world, from Natural Earth (public domain).

/// One piece of coast on each line, as longitude and latitude in degrees, in turn.
/// `tools/coastlines.py` writes the file.
const COASTLINES: &str = include_str!("../assets/coastlines.txt");

/// The coastlines as points on a sphere of radius 1 that turns with the Earth: x is at
/// longitude 0 and z is north.
#[must_use]
pub fn coastlines() -> Vec<Vec<[f64; 3]>> {
    COASTLINES.lines().map(piece).collect()
}

fn piece(line: &str) -> Vec<[f64; 3]> {
    let degrees: Vec<f64> = line
        .split_ascii_whitespace()
        .map(|number| {
            number
                .parse()
                .expect("the file is part of the program, and a test reads all of it")
        })
        .collect();
    degrees
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[longitude, latitude]| on_sphere(longitude, latitude))
        .collect()
}

fn on_sphere(longitude_deg: f64, latitude_deg: f64) -> [f64; 3] {
    let (sin_longitude, cos_longitude) = longitude_deg.to_radians().sin_cos();
    let (sin_latitude, cos_latitude) = latitude_deg.to_radians().sin_cos();
    [
        cos_latitude * cos_longitude,
        cos_latitude * sin_longitude,
        sin_latitude,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_near(point: [f64; 3], expected: [f64; 3]) {
        for (got, want) in point.iter().zip(expected) {
            assert!((got - want).abs() < 1e-9, "{point:?} is not {expected:?}");
        }
    }

    #[test]
    fn places_each_pair_on_the_sphere() {
        let points = piece("0 0 90 0 0 90 90 30");

        assert_eq!(points.len(), 4);
        assert_near(points[0], [1.0, 0.0, 0.0]);
        assert_near(points[1], [0.0, 1.0, 0.0]);
        assert_near(points[2], [0.0, 0.0, 1.0]);
        assert_near(points[3], [0.0, 30.0_f64.to_radians().cos(), 0.5]);
    }

    #[test]
    fn the_file_holds_the_coasts_of_the_whole_world() {
        let mut west_east = (0.0_f64, 0.0_f64);
        let mut south_north = (0.0_f64, 0.0_f64);
        for line in COASTLINES.lines() {
            let degrees: Vec<f64> = line.split(' ').map(|part| part.parse().unwrap()).collect();
            assert!(degrees.len() >= 4 && degrees.len() % 2 == 0, "{line}");
            for pair in degrees.chunks(2) {
                // Each pair by itself: `min` and `max` leave out a value that is not a number.
                assert!((-180.0..=180.0).contains(&pair[0]), "{line}");
                assert!((-90.0..=90.0).contains(&pair[1]), "{line}");
                west_east = (west_east.0.min(pair[0]), west_east.1.max(pair[0]));
                south_north = (south_north.0.min(pair[1]), south_north.1.max(pair[1]));
            }
        }

        assert!(west_east.0 < -170.0 && west_east.1 > 170.0, "{west_east:?}");
        assert!(
            south_north.0 < -60.0 && south_north.1 > 70.0,
            "{south_north:?}"
        );
        assert_eq!(coastlines().len(), COASTLINES.lines().count());
        assert!(coastlines().len() > 100);
    }
}
