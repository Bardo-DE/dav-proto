//! Discovery (feature `discover`): finding where an account's calendars and address books are,
//! starting from one URL a person typed.
//!
//! [`Walk`] does the work as a state machine with no I/O. It hands you the next request, you
//! send it, and you give back the status and body. When it has no more requests, it has found
//! what there was to find.
//!
//! ```
//! use dav_proto::discover::{Home, Reach, Uri, Walk};
//!
//! # let canned = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/dav/</d:href>
//! #   <d:propstat><d:prop><d:current-user-principal><d:href>/dav/p/ada/</d:href>
//! #   </d:current-user-principal></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
//! #   </d:response></d:multistatus>"#;
//! let endpoint: Uri = "https://dav.example.com/dav/".parse()?;
//! let mut walk = Walk::new(endpoint, Reach::Principal, &[]);
//!
//! while let Some(request) = walk.next_request() {
//!     // Send `request` with your HTTP client, adding your credentials, then
//!     // hand back the status and the body of the reply.
//! #   let _ = &request;
//! #   let (status, body) = (207, canned);
//!     walk.receive(status, body)?;
//! }
//!
//! let found = walk.finish();
//! assert_eq!(found.principal.unwrap().path(), "/dav/p/ada/");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The walk follows RFC 5397 and RFCs 4791 and 6352: ask the endpoint for the
//! `current-user-principal` and the home sets; if it names no home, ask the principal; and,
//! for [`Reach::Collections`], list each home for the calendars or address books in it.
//!
//! Every request carries a full URL, so `http::Request::try_from(request)` (feature `http`)
//! converts it for a client built on the `http` crate.

use crate::{Depth, Multistatus, PropName, Propfind, Request, Resource};
use std::collections::VecDeque;

pub use http::Uri;

/// Which kind of home to look for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Home {
    /// Calendars (`calendar-home-set`).
    Calendar,
    /// Address books (`addressbook-home-set`).
    Addressbook,
}

impl Home {
    fn property(self) -> PropName {
        match self {
            Home::Calendar => PropName::CALENDAR_HOME_SET,
            Home::Addressbook => PropName::ADDRESSBOOK_HOME_SET,
        }
    }

    fn resource(self) -> Resource {
        match self {
            Home::Calendar => Resource::Calendar,
            Home::Addressbook => Resource::AddressBook,
        }
    }
}

/// The principal's URL as the reply wrote it (a path or a URL), if it names one.
#[must_use]
pub fn current_user_principal(reply: &Multistatus) -> Option<String> {
    reply
        .first_hrefs(&PropName::CURRENT_USER_PRINCIPAL)
        .into_iter()
        .next()
        .map(str::to_owned)
}

/// The home-set hrefs for `home`, in order, each kept whole.
#[must_use]
pub fn home_set(reply: &Multistatus, home: Home) -> Vec<String> {
    reply
        .first_hrefs(&home.property())
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// The hrefs in `reply` that are calendars or address books, as `home` says: what a `PROPFIND`
/// at depth 1 on a home lists.
#[must_use]
pub fn collections(reply: &Multistatus, home: Home) -> Vec<String> {
    reply
        .iter()
        .filter(|response| response.resources().contains(&home.resource()))
        .map(|response| response.href().to_owned())
        .collect()
}

/// How far a walk goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The endpoint's `current-user-principal`, and no further.
    Principal,
    /// The principal's home sets.
    Homes,
    /// The calendars or address books in the home sets. A server that names no home is read
    /// as if the endpoint were one, and an endpoint that is itself a collection is its own
    /// only member.
    Collections,
}

/// Which hosts a walk may follow an href to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    /// Only the endpoint's own scheme, host and port. Nothing is ever sent to another host.
    #[default]
    SameOrigin,
    /// Wherever the server points. iCloud keeps each account's homes on another host.
    Anywhere,
}

/// A calendar or address book found in a home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    /// Which kind of home it was listed in.
    pub home: Home,
    /// Its href as the server wrote it.
    pub href: String,
    /// Its URL, with the trailing slash of a collection.
    pub url: Uri,
    /// Its `displayname`, when the server gave a non-empty one.
    pub display_name: Option<String>,
    /// Its `calendar-color`, when the server gave one.
    pub color: Option<String>,
}

/// What a walk found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    /// The principal's URL.
    pub principal: Option<Uri>,
    /// The home sets of each home asked for, as URLs with a trailing slash, in the server's
    /// order and without repeats.
    pub homes: Vec<(Home, Vec<Uri>)>,
    /// The collections in the homes, without repeats ([`Reach::Collections`] only).
    pub collections: Vec<Collection>,
}

impl Found {
    /// The homes the server named for `home`.
    #[must_use]
    pub fn homes_of(&self, home: Home) -> &[Uri] {
        self.homes
            .iter()
            .find(|(h, _)| *h == home)
            .map_or(&[], |(_, urls)| urls.as_slice())
    }
}

/// Why a reply ended the walk.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The server refused the credentials (401 or 403).
    #[error("the server refused the credentials")]
    Unauthorized,
    /// The server answered with a status that is neither a success nor a refusal.
    #[error("the server answered {0}")]
    Status(u16),
    /// A success whose body was not a multistatus.
    #[error("the reply is not a multistatus")]
    Unreadable(#[source] crate::Error),
}

/// The discovery state machine. See the [module docs](self) for the loop to drive it with.
#[derive(Debug)]
pub struct Walk {
    endpoint: Uri,
    scope: Scope,
    reach: Reach,
    wants: Vec<Home>,
    stage: Stage,
    pending: Option<Request>,
    principal: Option<Uri>,
    homes: Vec<(Home, Vec<Uri>)>,
    collections: Vec<Collection>,
}

#[derive(Debug)]
enum Stage {
    /// Waiting for the reply from the endpoint.
    Endpoint,
    /// Waiting for the reply from the principal, for the homes the endpoint did not name.
    Principal(Vec<Home>),
    /// Waiting for the listing of a home; the rest are still to list.
    Listing(Home, Uri, VecDeque<(Home, Uri)>),
    /// Nothing more to ask.
    Done,
}

impl Walk {
    /// Starts a walk from `endpoint`, an absolute URL, to `reach`, looking for the `homes`
    /// asked for (none for [`Reach::Principal`]). The first request is ready at once.
    #[must_use]
    pub fn new(endpoint: Uri, reach: Reach, homes: &[Home]) -> Self {
        let mut first = Propfind::new(endpoint.to_string()).prop(PropName::CURRENT_USER_PRINCIPAL);
        if reach != Reach::Principal {
            first = first.props(homes.iter().map(|home| home.property()));
        }
        Walk {
            endpoint,
            scope: Scope::default(),
            reach,
            wants: homes.to_vec(),
            stage: Stage::Endpoint,
            pending: Some(first.build()),
            principal: None,
            homes: Vec::new(),
            collections: Vec::new(),
        }
    }

    /// Sets which hosts the walk may follow an href to. The default is [`Scope::SameOrigin`].
    #[must_use]
    pub fn scope(mut self, scope: Scope) -> Self {
        self.scope = scope;
        self
    }

    /// The request waiting for a reply, or `None` when the walk is over.
    ///
    /// It stays the same until you call [`receive`](Walk::receive).
    #[must_use]
    pub fn next_request(&self) -> Option<Request> {
        self.pending.clone()
    }

    /// Takes the reply to the request from [`next_request`](Walk::next_request): its HTTP
    /// status and its body.
    ///
    /// An error ends the walk, and [`finish`](Walk::finish) then gives what was found before
    /// it. Calling this when the walk is over does nothing.
    ///
    /// # Errors
    ///
    /// Fails when the reply is a refusal (401 or 403), another failing status, or a success
    /// whose body is not a multistatus.
    pub fn receive(&mut self, status: u16, body: &str) -> Result<(), Error> {
        let stage = std::mem::replace(&mut self.stage, Stage::Done);
        self.pending = None;
        if matches!(stage, Stage::Done) {
            return Ok(());
        }
        let reply = read(status, body)?;
        match stage {
            Stage::Endpoint => self.endpoint_replied(&reply),
            Stage::Principal(missing) => {
                let base = self
                    .principal
                    .clone()
                    .unwrap_or_else(|| self.endpoint.clone());
                for home in missing {
                    self.name_homes(home, &reply, &base);
                }
                self.homes_known();
            }
            Stage::Listing(home, url, rest) => {
                self.listed(home, &reply, &url);
                self.list_next(rest);
            }
            Stage::Done => {}
        }
        Ok(())
    }

    /// The principal, once the endpoint's reply has been read. It stays known when a later
    /// reply fails.
    #[must_use]
    pub fn principal(&self) -> Option<&Uri> {
        self.principal.as_ref()
    }

    /// Ends the walk and returns what it found. After an error, this is what was found
    /// before it.
    #[must_use]
    pub fn finish(self) -> Found {
        Found {
            principal: self.principal,
            homes: self.homes,
            collections: self.collections,
        }
    }

    fn endpoint_replied(&mut self, reply: &Multistatus) {
        self.principal = current_user_principal(reply)
            .and_then(|href| self.resolve(&self.endpoint, &href, false));
        if self.reach == Reach::Principal {
            return;
        }
        let endpoint = self.endpoint.clone();
        let mut missing = Vec::new();
        for home in self.wants.clone() {
            if !self.name_homes(home, reply, &endpoint) {
                missing.push(home);
            }
        }
        let principal = self.principal.clone();
        match principal {
            Some(principal) if !missing.is_empty() => {
                let request = Propfind::new(principal.to_string())
                    .props(missing.iter().map(|home| home.property()))
                    .build();
                self.stage = Stage::Principal(missing);
                self.pending = Some(request);
            }
            _ => self.homes_known(),
        }
    }

    /// Records the homes `reply` names for `home`, and says whether it named any.
    fn name_homes(&mut self, home: Home, reply: &Multistatus, base: &Uri) -> bool {
        let hrefs = home_set(reply, home);
        let mut urls: Vec<Uri> = Vec::new();
        for href in &hrefs {
            if let Some(url) = self.resolve(base, href, true)
                && !urls.contains(&url)
            {
                urls.push(url);
            }
        }
        self.set_homes(home, urls);
        !hrefs.is_empty()
    }

    fn set_homes(&mut self, home: Home, urls: Vec<Uri>) {
        self.homes.retain(|(h, _)| *h != home);
        self.homes.push((home, urls));
    }

    fn homes_known(&mut self) {
        if self.reach == Reach::Homes {
            return;
        }
        let mut queue = VecDeque::new();
        for home in self.wants.clone() {
            let mut urls = self.found_homes(home);
            if urls.is_empty() {
                // A server that names no home is read as if the endpoint were it.
                urls.extend(self.resolve(&self.endpoint, self.endpoint.path(), true));
                self.set_homes(home, urls.clone());
            }
            queue.extend(urls.into_iter().map(|url| (home, url)));
        }
        self.list_next(queue);
    }

    fn found_homes(&self, home: Home) -> Vec<Uri> {
        self.homes
            .iter()
            .find(|(h, _)| *h == home)
            .map(|(_, urls)| urls.clone())
            .unwrap_or_default()
    }

    fn list_next(&mut self, mut queue: VecDeque<(Home, Uri)>) {
        let Some((home, url)) = queue.pop_front() else {
            return;
        };
        let request = Propfind::new(url.to_string())
            .depth(Depth::One)
            .props([
                PropName::RESOURCETYPE,
                PropName::DISPLAYNAME,
                PropName::CALENDAR_COLOR,
            ])
            .build();
        self.stage = Stage::Listing(home, url, queue);
        self.pending = Some(request);
    }

    fn listed(&mut self, home: Home, listing: &Multistatus, base: &Uri) {
        for href in collections(listing, home) {
            let Some(url) = self.resolve(base, &href, true) else {
                continue;
            };
            if self.collections.iter().any(|c| c.url == url) {
                continue;
            }
            let response = listing.get(&href);
            let text = |name: &PropName| {
                response
                    .and_then(|r| r.value(name))
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            };
            self.collections.push(Collection {
                home,
                display_name: text(&PropName::DISPLAYNAME),
                color: text(&PropName::CALENDAR_COLOR),
                href,
                url,
            });
        }
    }

    /// The URL an href names in a reply from `base`: a path on `base`'s origin, or a URL. A
    /// space in it is written `%20`. `None` for what is not a web URL, or (with
    /// [`Scope::SameOrigin`]) for another origin than the endpoint's. With `collection`, a
    /// trailing slash is added.
    fn resolve(&self, base: &Uri, href: &str, collection: bool) -> Option<Uri> {
        let href = href.trim();
        if href.is_empty() {
            return None;
        }
        let mut text = if href.contains("://") {
            href.to_owned()
        } else {
            format!(
                "{}://{}/{}",
                base.scheme_str()?,
                base.authority()?,
                href.trim_start_matches('/')
            )
        };
        text = text.replace(' ', "%20");
        if collection && !text.ends_with('/') {
            text.push('/');
        }
        let uri: Uri = text.parse().ok()?;
        uri.authority()?;
        let web = matches!(uri.scheme_str(), Some("http" | "https"));
        let allowed = match self.scope {
            Scope::Anywhere => true,
            Scope::SameOrigin => origin(&uri) == origin(&self.endpoint),
        };
        (web && allowed).then_some(uri)
    }
}

/// Scheme, host and port, with the scheme's default port filled in.
fn origin(uri: &Uri) -> Option<(String, String, u16)> {
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    let port = uri.port_u16().unwrap_or(match scheme.as_str() {
        "https" => 443,
        _ => 80,
    });
    Some((scheme, uri.host()?.to_ascii_lowercase(), port))
}

fn read(status: u16, body: &str) -> Result<Multistatus, Error> {
    match status {
        401 | 403 => Err(Error::Unauthorized),
        200..=299 => body.parse().map_err(Error::Unreadable),
        other => Err(Error::Status(other)),
    }
}
