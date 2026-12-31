// A very small ONNX model for tests, written byte by byte. It answers the same numbers for
// every picture. The tests of two crates include this file, because CI has no real model.

/// One field of a protobuf message: its number, then its length and bytes.
fn field(number: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![number << 3 | 2];
    out.extend(varint(bytes.len()));
    out.extend_from_slice(bytes);
    out
}

/// One whole number field.
fn number(number: u8, value: usize) -> Vec<u8> {
    let mut out = vec![number << 3];
    out.extend(varint(value));
    out
}

/// Seven bits of the value in each byte, the lowest first. A set top bit means that more follow.
fn varint(mut value: usize) -> Vec<u8> {
    let mut out = Vec::new();
    while value >= 128 {
        out.push(u8::try_from(value % 128).unwrap() | 128);
        value /= 128;
    }
    out.push(u8::try_from(value).unwrap());
    out
}

/// The name and the shape of a graph input or output of 32-bit floats.
fn value_info(name: &str, shape: &[usize]) -> Vec<u8> {
    let dims: Vec<u8> = shape
        .iter()
        .flat_map(|&side| field(1, &number(1, side)))
        .collect();
    let tensor = [number(1, 1), field(2, &dims)].concat();
    [field(1, name.as_bytes()), field(2, &field(1, &tensor))].concat()
}

/// The bytes of a model that reads a picture of 640 by 640 and answers `values`, shaped as
/// `shape`.
pub fn model_bytes(shape: &[usize], values: &[f32]) -> Vec<u8> {
    let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    let dims: Vec<u8> = shape.iter().flat_map(|&side| number(1, side)).collect();
    let tensor = [dims, number(2, 1), field(8, b"answer"), field(9, &raw)].concat();
    let node = [
        field(1, b"answer"),
        field(2, b"output"),
        field(4, b"Identity"),
    ]
    .concat();
    let graph = [
        field(1, &node),
        field(2, b"made-up"),
        field(5, &tensor),
        field(11, &value_info("images", &[1, 3, 640, 640])),
        field(12, &value_info("output", shape)),
    ]
    .concat();
    let opset = number(2, 12);
    [number(1, 7), field(7, &graph), field(8, &opset)].concat()
}
