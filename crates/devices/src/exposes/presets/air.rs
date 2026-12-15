//! The air quality presets (`e.pm25()`, `e.voc()`, ..).

use super::{Expose, access};

pub fn aqi() -> Expose {
    Expose::numeric("aqi", access::STATE).with_description("Air quality index")
}
pub fn hcho() -> Expose {
    Expose::numeric("hcho", access::STATE)
        .with_label("HCHO")
        .with_unit("mg/m³")
        .with_description("Measured HCHO value")
}
pub fn pm10() -> Expose {
    Expose::numeric("pm10", access::STATE)
        .with_label("PM10")
        .with_unit("µg/m³")
        .with_description("Measured PM10 (particulate matter) concentration")
}
pub fn pm25() -> Expose {
    Expose::numeric("pm25", access::STATE)
        .with_label("PM25")
        .with_unit("µg/m³")
        .with_description("Measured PM2.5 (particulate matter) concentration")
}
pub fn voc() -> Expose {
    Expose::numeric("voc", access::STATE)
        .with_label("VOC")
        .with_unit("µg/m³")
        .with_description("Measured VOC value")
}
