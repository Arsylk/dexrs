//! The appended-key decryptor's evaluation (`docs/DEOBF.md` §11.2): one JVM-helper request
//! that decrypts a blob with the configured transformation and the blob's last
//! `key-tail-len` bytes as the key ([`crate::jdk::appended`]), and the reading of its
//! plaintext under the mode's assumption.

use dexrs_ir::Fuel;
use dexrs_plugin::{JdkReply, WireArray, WireValue};

use super::Evaluator;
use crate::jdk::appended::{
    AppendedKeyOutcome, Discard, appended_key_request, assumption, decode_plaintext, is_printable,
};
use crate::refusal::{Reason, Refusal};

impl Evaluator<'_, '_> {
    /// Decrypts `blob` as an appended-key decryptor would (`Eval.tryDecrypt:73`), with the
    /// options' `cipher` and `key-tail-len`, through the run's JVM helper. The candidate's
    /// body is not read: the result rests on §11.2's assumption, and no `Effects` come with
    /// it. A helper infrastructure failure is kept ([`jdk_failure`](Self::jdk_failure)).
    ///
    /// Fuel: [`dexrs_plugin::JdkRequest::fuel`] of the request (before it is sent) and of the
    /// reply (after), then one unit per plaintext byte decoded; a cached reply charges the
    /// same.
    pub fn appended_key(&mut self, blob: &[i8], fuel: &mut Fuel) -> AppendedKeyOutcome {
        let opts = self.cx.opts;
        let tail = opts.key_tail_len as usize;
        let Some(req) = appended_key_request(blob, &opts.cipher, tail) else {
            return AppendedKeyOutcome::Discarded(Discard::Short);
        };
        let Some(jdk) = self.helper.jdk else {
            return AppendedKeyOutcome::Refused(Refusal::new(
                Reason::HelperAbsent,
                "appended-key decryptor",
            ));
        };
        if req.check().is_err() {
            return AppendedKeyOutcome::Refused(Refusal::new(
                Reason::Unrepresentable,
                "appended-key request",
            ));
        }
        let ask = req.fuel(&JdkReply::Void);
        if fuel.consume(ask).is_err() {
            return AppendedKeyOutcome::Refused(Refusal::budget());
        }
        let reply = match jdk.call(&req) {
            Ok(reply) => reply,
            Err(failure) => {
                if self.helper.failure.is_none() {
                    self.helper.failure = Some(failure);
                }
                return AppendedKeyOutcome::Refused(Refusal::new(
                    Reason::HelperFailure,
                    "helper infrastructure failure",
                ));
            }
        };
        if fuel.consume(req.fuel(&reply).saturating_sub(ask)).is_err() {
            return AppendedKeyOutcome::Refused(Refusal::budget());
        }
        let bytes = match reply {
            JdkReply::Value(WireValue::Array(WireArray::Byte(bytes))) => bytes,
            JdkReply::Threw { .. } => return AppendedKeyOutcome::Discarded(Discard::Threw),
            JdkReply::Refused { .. } => {
                return AppendedKeyOutcome::Refused(Refusal::new(
                    Reason::HelperRefused,
                    "appended-key decryptor",
                ));
            }
            JdkReply::Value(_) | JdkReply::Void => {
                return AppendedKeyOutcome::Refused(Refusal::new(
                    Reason::Unrepresentable,
                    "appended-key reply",
                ));
            }
        };
        if fuel.consume(bytes.len() as u64).is_err() {
            return AppendedKeyOutcome::Refused(Refusal::budget());
        }
        let Some(units) = decode_plaintext(&bytes) else {
            return AppendedKeyOutcome::Discarded(Discard::Malformed);
        };
        if !is_printable(&units) {
            return AppendedKeyOutcome::Discarded(Discard::NotPrintable);
        }
        AppendedKeyOutcome::Decrypted {
            value: WireValue::String(units.into_boxed_slice()),
            assumption: assumption(&opts.cipher, tail).into_boxed_str(),
        }
    }
}
