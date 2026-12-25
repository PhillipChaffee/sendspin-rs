//! Guards for the 24-bit sample conversion, checked over every input.

use super::Conversion;

#[test]
fn every_24_bit_value_survives_the_conversion() {
    for value in -(1_i32 << 23)..(1 << 23) {
        // The low three bytes of an `i32` are its 24-bit two's complement form.
        let [low, mid, high, _] = value.to_le_bytes();
        assert_eq!(i32::from_i24_le([low, mid, high]), value);
        assert_eq!(i32::from_i24_be([high, mid, low]), value);
    }
}
