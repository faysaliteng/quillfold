//! Asks the system whether it trusts whoever issued a certificate. Nothing goes over the network for this.

/// `certs` starts with the certificate in question, and `at` is the time that counts, if that is not now.
/// None if the system could not be asked.
#[cfg(target_os = "macos")]
pub(crate) fn trusted(certs: &[Vec<u8>], at: Option<i64>) -> Option<bool> {
    use security_framework::{certificate::SecCertificate, policy::SecPolicy, trust::SecTrust};
    let certs = certs.iter().map(|c| SecCertificate::from_der(c)).collect::<Result<Vec<_>, _>>().ok()?;
    let mut t = SecTrust::create_with_certificates(&certs, &[SecPolicy::create_x509()]).ok()?;
    t.set_network_fetch_allowed(false).ok()?;
    if let Some(at) = at {
        // This system counts from the year 2001.
        t.set_trust_verify_date(&core_foundation::date::CFDate::new((at - 978_307_200) as f64)).ok()?;
    }
    Some(t.evaluate_with_error().is_ok())
}

/// `certs` starts with the certificate in question, and `at` is the time that counts, if that is not now.
/// None if the system could not be asked.
#[cfg(windows)]
pub(crate) fn trusted(certs: &[Vec<u8>], at: Option<i64>) -> Option<bool> {
    use std::ptr::null;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Security::Cryptography::*;
    let first = certs.first()?;
    unsafe {
        let store = CertOpenStore(CERT_STORE_PROV_MEMORY, 0, Default::default(), 0, null());
        if store.is_null() {
            return None;
        }
        for c in certs {
            CertAddEncodedCertificateToStore(store, X509_ASN_ENCODING, c.as_ptr(), c.len() as u32, CERT_STORE_ADD_ALWAYS, std::ptr::null_mut());
        }
        let mut answer = None;
        let leaf = CertCreateCertificateContext(X509_ASN_ENCODING, first.as_ptr(), first.len() as u32);
        if !leaf.is_null() {
            let para = CERT_CHAIN_PARA { cbSize: size_of::<CERT_CHAIN_PARA>() as u32, ..Default::default() };
            let mut chain = std::ptr::null_mut();
            // This system counts tenths of microseconds from the year 1601.
            let at = at.map(|t| (t + 11_644_473_600) as u64 * 10_000_000).map(|t| FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 });
            let flags = CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL | CERT_CHAIN_DISABLE_AIA;
            if CertGetCertificateChain(Default::default(), leaf, at.as_ref().map_or(null(), |t| t), store, &para, flags, null(), &mut chain) != 0 {
                // No error at all: valid now, every signature right, and up to a root that Windows trusts.
                answer = Some((*chain).TrustStatus.dwErrorStatus == 0);
                CertFreeCertificateChain(chain);
            }
            CertFreeCertificateContext(leaf);
        }
        CertCloseStore(store, 0);
        answer
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn trusted(_: &[Vec<u8>], _: Option<i64>) -> Option<bool> {
    None
}
