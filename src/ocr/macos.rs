//! The text recognition that comes with macOS (the Vision framework).

use super::{Line, Page, Recognizer, Word};
use objc2::rc::{Retained, autoreleasepool};
use objc2::{AnyThread, available, msg_send};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSRange};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRectangleObservation, VNRequest,
    VNRequestTextRecognitionLevel,
};

pub struct Vision;

impl Recognizer for Vision {
    fn recognize(&self, image: &[u8]) -> Result<Page, String> {
        autoreleasepool(|_| {
            let data = NSData::with_bytes(image);
            let handler = VNImageRequestHandler::initWithData_options(
                VNImageRequestHandler::alloc(),
                &data,
                &NSDictionary::new(),
            );
            let request = VNRecognizeTextRequest::new();
            request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
            request.setUsesLanguageCorrection(true);
            if available!(macos = 13.0) {
                request.setAutomaticallyDetectsLanguage(true);
            }
            let as_request: Retained<VNRequest> =
                Retained::into_super(Retained::into_super(request.clone()));
            let requests = NSArray::from_retained_slice(&[as_request]);
            handler
                .performRequests_error(&requests)
                .map_err(|e| e.localizedDescription().to_string())?;

            let mut lines = Vec::new();
            let Some(results) = request.results() else {
                return Ok(Page::default());
            };
            for obs in results.iter() {
                let Some(best) = obs.topCandidates(1).firstObject() else {
                    continue;
                };
                let text = best.string().to_string();
                // Boxes are fractions of the picture, measured from its
                // bottom-left corner.
                let line_box = unsafe { obs.boundingBox() };
                let (top, bottom) = (
                    1.0 - (line_box.origin.y + line_box.size.height) as f32,
                    1.0 - line_box.origin.y as f32,
                );
                let mut words = Vec::new();
                // Positions in the string are counted in UTF-16 units.
                let mut at = 0usize;
                for piece in text.split_inclusive(char::is_whitespace) {
                    let units = piece.encode_utf16().count();
                    let word = piece.trim_end();
                    if !word.is_empty() {
                        let range = NSRange::new(at, word.encode_utf16().count());
                        let found: Result<Retained<VNRectangleObservation>, Retained<NSError>> =
                            unsafe { msg_send![&*best, boundingBoxForRange: range, error: _] };
                        let (x0, x1) = match found {
                            Ok(r) => {
                                let b = unsafe { r.boundingBox() };
                                (b.origin.x as f32, (b.origin.x + b.size.width) as f32)
                            }
                            Err(_) => (
                                line_box.origin.x as f32,
                                (line_box.origin.x + line_box.size.width) as f32,
                            ),
                        };
                        words.push(Word {
                            text: word.to_string(),
                            x0,
                            x1,
                        });
                    }
                    at += units;
                }
                let sure = best.confidence();
                lines.push(Line {
                    top,
                    bottom,
                    words,
                    sure,
                    base: None,
                });
            }
            Ok(Page::of(lines))
        })
    }
}
