//! Print the clients this build has, one per line: `name format hints
//! prebuilt` (`hints`/`prebuilt` are `yes`/`no`). CI scripts read it instead of
//! keeping their own client lists.

fn main() {
    print!("{}", input_gen::list_clients());
}
