//! Says how the mail of a folder is sorted into tabs, in numbers only.
use denlomail_core::store::Store;
fn main() {
    let folder = std::env::args().nth(1).expect("a folder");
    let store = Store::open(&std::path::Path::new(&folder).join("mail.db")).unwrap();
    for news in store.tab_news(0).unwrap() {
        println!("{:?}: {} unread, {} new", news.tab, news.unread, news.new);
    }
}
