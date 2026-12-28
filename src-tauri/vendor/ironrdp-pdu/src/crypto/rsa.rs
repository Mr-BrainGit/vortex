use std::io;

use der_parser::parse_der;
use num_bigint::BigUint;

/// The narrowest RSA modulus accepted from a server, in bytes: the width of the 512-bit key of [2.2.1.4.3.1.1.1] RSA
/// Public Key (RSA_PUBLIC_KEY).
///
/// VORTEX: upstream counts significant bits, which refuses the 511-bit modulus that xrdp 0.9 and WALLIX send.
///
/// [2.2.1.4.3.1.1.1]: https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/fe93545c-772a-4ade-9d02-ad1e0d81b6af
const MIN_MODULUS_LEN: usize = 64;

pub(crate) fn encrypt_with_public_key(message: &[u8], public_key_der: &[u8]) -> io::Result<Vec<u8>> {
    let (_, der_object) = parse_der(public_key_der).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unable to parse public key from DER: {err:?}"),
        )
    })?;

    let der_object_sequence = der_object.as_sequence().map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unable to extract a sequence from the DER object: {err:?}"),
        )
    })?;

    if der_object_sequence.len() != 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "DER object sequence is empty",
        ));
    }

    let n = der_object_sequence[0].as_slice().map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unable to extract a slice from public key modulus sequence: {err:?}"),
        )
    })?;

    let e = der_object_sequence[1].as_slice().map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unable to extract a slice from public key exponent sequence: {err:?}"),
        )
    })?;

    // A positive DER integer can have a leading sign byte that is not part of the RSA key width.
    let n = n.strip_prefix(&[0]).unwrap_or(n);
    let mut result = encrypt_le(message, &BigUint::from_bytes_be(n), &BigUint::from_bytes_be(e), n.len())?;
    result.extend_from_slice(&[0; 8]);
    Ok(result)
}

pub(crate) fn encrypt_le(message: &[u8], n: &BigUint, e: &BigUint, modulus_len: usize) -> io::Result<Vec<u8>> {
    if modulus_len < MIN_MODULUS_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("RSA public key modulus is shorter than {MIN_MODULUS_LEN} bytes"),
        ));
    }
    let message = BigUint::from_bytes_le(message);
    // The server can only recover a message smaller than the modulus. This also refuses zero, on which `modpow` panics.
    if message >= *n {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "RSA public key modulus is not larger than the message",
        ));
    }
    let mut result = message.modpow(e, n).to_bytes_le();
    result.resize(modulus_len, 0);
    Ok(result)
}
