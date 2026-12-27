//! 对着一个真的后台程序走一遍：把 `GLEANIT_TEST_HOME` 指向它的临时家目录。没有设就跳过。

use std::path::PathBuf;

use gleanit_types::products::ProductAct;
use gleanit_window::daemon::{Ask, Daemon, Told, Trouble};

#[test]
fn talks_to_a_real_daemon() {
    let Some(home) = std::env::var_os("GLEANIT_TEST_HOME") else {
        return;
    };
    let daemon = Daemon::new(PathBuf::from(home));
    assert!(matches!(daemon.ask(Ask::Sent), Told::Sent(Ok(_))));
    let Told::Products(Ok(view)) = daemon.ask(Ask::Products) else {
        unreachable!("no products")
    };
    let names: Vec<_> = view.products.iter().map(|row| &row.product).collect();
    assert_eq!(names, ["jellit", "sayit"]);
    assert!(matches!(
        daemon.ask(Ask::Act {
            product: String::from("tasteit"),
            act: ProductAct::Link,
            code: None,
        }),
        Told::Acted {
            view: Err(Trouble::Refused { .. }),
            ..
        }
    ));
}
