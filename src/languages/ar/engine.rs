use crate::languages::shared::reshaper;
use crate::languages::shared::reverser;

pub fn process(text: &str) -> String {
    reverser::reverse(&reshaper::reshape(text))
}
