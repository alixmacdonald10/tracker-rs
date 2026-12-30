use tracker_image::SkyPosition;

/// The angle between two sky positions in degrees.
pub fn separation_deg(a: SkyPosition, b: SkyPosition) -> f64 {
    let (dec_a, dec_b) = (a.dec_deg.to_radians(), b.dec_deg.to_radians());
    let half_ra = ((a.ra_deg - b.ra_deg).to_radians() / 2.0).sin();
    let half_dec = ((dec_a - dec_b) / 2.0).sin();
    let h = half_dec * half_dec + dec_a.cos() * dec_b.cos() * half_ra * half_ra;
    (2.0 * h.sqrt().asin()).to_degrees()
}
