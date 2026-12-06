//! `ObjectRef::is_equivalent` and `equivalence_hash` across encodings of
//! the same IIOP profile: the JDK's ORB writes a reference it passes on
//! again in big-endian byte order (seen by running it: `string_to_object`
//! then `object_to_string` of the little-endian IOR below gives the
//! big-endian one), and OpenRTM-aist finds its own ports in a connector
//! profile by `_is_equivalent`.

use rustorb_core::{Orb, OrbOptions};

// A reference written by rustorb (little endian: host "vm", port 36941,
// a 21-byte object key, code sets and ORB type components)...
const LITTLE: &str = "IOR:010000001a00000049444c3a4f70656e52544d2f496e506f72744364723a312e300000000100000000000000500000000101020003000000766d00004d90000015000000fe35fd34dc7344f97d35fd34dc7344f97d00000017000000010000000100000018000000010000000100010501000000010001000901010000000000";
// ...and as the JDK's ORB passes it on (big endian).
const BIG: &str = "IOR:000000000000001a49444c3a4f70656e52544d2f496e506f72744364723a312e300000000000000100000000000000500001020000000003766d0000904d000000000015fe35fd34dc7344f97d35fd34dc7344f97d00000017000000000000010000000100000018000000000501000100000001000100010001010900000000";

#[test]
fn byte_order_of_the_profile_does_not_matter() {
    let orb = Orb::with_options(OrbOptions::default()).unwrap();
    let a = orb.string_to_object(LITTLE).unwrap().unwrap();
    let b = orb.string_to_object(BIG).unwrap().unwrap();
    assert!(a.is_equivalent(&b));
    assert!(b.is_equivalent(&a));
    assert_eq!(a.equivalence_hash(), b.equivalence_hash());

    // Another port is another object.
    let other = LITTLE.replace("766d00004d90", "766d00004e90");
    let c = orb.string_to_object(&other).unwrap().unwrap();
    assert!(!a.is_equivalent(&c));
    // Another object key too.
    let other = LITTLE.replace("fe35fd34dc7344f97d35", "fe35fd34dc7344f97d36");
    let d = orb.string_to_object(&other).unwrap().unwrap();
    assert!(!a.is_equivalent(&d));
    orb.destroy().unwrap();
}
