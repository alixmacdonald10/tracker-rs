// A made-up FITS file, as a telescope writes it. The tests of this crate include this file, so
// that a new header rule of the reader is one change.

/// The bytes of an image of `width` by `height`, taken for 10 s from `date`. The pixel that
/// points at the made-up middle of the sky is `reference`, counted from 1. `value` gives the
/// pixel at a column and a row.
pub fn fits_bytes(
    [width, height]: [usize; 2],
    date: &str,
    reference: [f64; 2],
    value: impl Fn(usize, usize) -> u16,
) -> Vec<u8> {
    let date = format!("'{date}'");
    let [columns, rows] = [width, height].map(|side| side.to_string());
    let [reference_column, reference_row] = reference.map(|place| place.to_string());
    let cards = [
        ("SIMPLE", "T"),
        ("BITPIX", "16"),
        ("NAXIS", "2"),
        ("NAXIS1", &columns),
        ("NAXIS2", &rows),
        ("BZERO", "32768.0"),
        ("DATE-OBS", &date),
        ("EXPTIME", "10.0"),
        ("OBSLAT", "'10.5'"),
        ("OBSLON", "'20.25'"),
        ("OBSALT", "'300'"),
        ("CTYPE1", "'RA---TAN'"),
        ("CTYPE2", "'DEC--TAN'"),
        ("CRPIX1", &reference_column),
        ("CRPIX2", &reference_row),
        ("CRVAL1", "150.0"),
        ("CRVAL2", "2.0"),
        ("CD1_1", "-0.001"),
        ("CD2_2", "0.001"),
    ];
    let mut bytes: Vec<u8> = cards
        .iter()
        .flat_map(|(key, value)| format!("{:<80}", format!("{key:<8}= {value:>20}")).into_bytes())
        .chain(format!("{:<80}", "END").into_bytes())
        .collect();
    bytes.resize(2880, b' ');
    for row in 0..height {
        for column in 0..width {
            // FITS stores an unsigned pixel moved down by half of its range.
            bytes.extend_from_slice(&(value(column, row) ^ 0x8000).to_be_bytes());
        }
    }
    bytes.resize(bytes.len().next_multiple_of(2880), 0);
    bytes
}
