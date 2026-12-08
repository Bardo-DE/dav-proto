//! Discovery: finding where an account's calendars and address books are, starting from one
//! URL a person typed.
//!
//! [`Discovery`] does the work as a state machine with no I/O. You ask it what to do next with
//! [`poll`](Discovery::poll): it says to send a request, to decide about a redirect, or that it
//! is done. You send the request with your HTTP client and hand the status and body of the
//! reply to [`handle_response`](Discovery::handle_response).
//!
//! ```
//! use dav_proto::discovery::{Discovered, Discovery, Step, Uri, Until};
//!
//! # let canned = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/dav/</d:href>
//! #   <d:propstat><d:prop><d:current-user-principal><d:href>/dav/p/ada/</d:href>
//! #   </d:current-user-principal></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
//! #   </d:response></d:multistatus>"#;
//! let endpoint: Uri = "https://dav.example.com/dav/".parse()?;
//! let mut discovery = Discovery::new(endpoint).until(Until::Principal);
//!
//! let discovered: Discovered = loop {
//!     match discovery.poll() {
//!         Step::Send(request) => {
//!             // Send `request` with your HTTP client, adding your credentials, then
//!             // hand back the status and the body of the reply.
//! #           let _ = &request;
//! #           let (status, body) = (207, canned.as_bytes());
//!             discovery.handle_response(status, body)?;
//!         }
//!         // The server redirected. Whether to follow it, and with which credentials, is
//!         // yours to decide: see `Discovery::handle_redirect`.
//!         Step::Redirect(uri) => discovery.follow(uri)?,
//!         Step::Done(discovered) => break discovered,
//!         step => return Err(format!("unexpected step: {step:?}").into()),
//!     }
//! };
//! assert_eq!(discovered.principal.unwrap().path(), "/dav/p/ada/");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # What it asks
//!
//! Discovery follows RFC 5397 and RFCs 4791 and 6352: ask the endpoint for the
//! `current-user-principal` and the home sets; if it names no home set, ask the principal; and,
//! for [`Until::Collections`], list each home set for the calendars or address books in it.
//!
//! # Redirects
//!
//! A server often answers the first request with a redirect, for instance from
//! `/.well-known/caldav` (RFC 6764). A redirect can lead to another host, which may not be
//! trusted with your credentials, so discovery never follows one by itself. Pass the `Location`
//! header of a 3xx reply to [`handle_redirect`](Discovery::handle_redirect); the next
//! [`poll`](Discovery::poll) is then [`Step::Redirect`] with the address to go to. Call
//! [`follow`](Discovery::follow) to send the same request there, or
//! [`stop`](Discovery::stop) to give up.
//!
//! # Errors
//!
//! A reply that cannot be used is an [`Error`], and it ends discovery: the next
//! [`poll`](Discovery::poll) is [`Step::Done`] with what was found before it. A principal found
//! by the first reply is kept when a later reply fails.
//!
//! # The `http` crate
//!
//! This module needs the `http` crate, and makes [`http::Uri`] part of this crate's public
//! API: endpoints and everything found are [`Uri`] values. Every request carries a full URL,
//! so `http::Request::try_from(request)` converts it for a client built on `http`.

use crate::{Depth, Multistatus, PropertyName, Propfind, Request};
use std::collections::VecDeque;

pub use crate::HomeSetKind;
pub use http::Uri;

/// The most redirects discovery follows for one request.
const MAX_REDIRECTS: u8 = 5;

/// How far discovery goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Until {
    /// The endpoint's `current-user-principal`, and no further.
    Principal,
    /// The principal's home sets.
    HomeSets,
    /// The calendars or address books in the home sets. A server that names no home set is
    /// read as if the endpoint were one, and an endpoint that is itself a collection is its
    /// own only member.
    Collections,
}

/// Which hosts discovery may follow an href to.
///
/// Discovery sends credentials-bearing requests wherever an href points, so the default keeps
/// them on the endpoint's own origin: scheme, host and port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Origin {
    /// Only the endpoint's own scheme, host and port. Nothing is ever sent to another host.
    #[default]
    Same,
    /// Wherever the server points. iCloud keeps each account's home sets on another host.
    Any,
}

/// A calendar or address book found in a home set.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Collection {
    /// Which kind of home set it was listed in.
    pub kind: HomeSetKind,
    /// Its href as the server wrote it.
    pub href: String,
    /// Its URL, with the trailing slash of a collection.
    pub url: Uri,
    /// Its `displayname`, when the server gave a non-empty one.
    pub display_name: Option<String>,
    /// Its `calendar-color`, when the server gave one.
    pub color: Option<String>,
}

/// What discovery found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Discovered {
    /// The principal's URL.
    pub principal: Option<Uri>,
    /// The calendar home sets, as URLs with a trailing slash, in the server's order and
    /// without repeats. Empty unless asked for.
    pub calendar_home_sets: Vec<Uri>,
    /// The address book home sets, as URLs with a trailing slash, in the server's order and
    /// without repeats. Empty unless asked for.
    pub address_book_home_sets: Vec<Uri>,
    /// The collections in the home sets, without repeats ([`Until::Collections`] only).
    pub collections: Vec<Collection>,
}

impl Discovered {
    /// The home sets the server named for `kind`.
    #[must_use]
    pub fn home_sets(&self, kind: HomeSetKind) -> &[Uri] {
        match kind {
            HomeSetKind::Calendar => &self.calendar_home_sets,
            HomeSetKind::AddressBook => &self.address_book_home_sets,
        }
    }

    /// The collections found in home sets of `kind`: the calendars, or the address books.
    pub fn collections_of(&self, kind: HomeSetKind) -> impl Iterator<Item = &Collection> {
        self.collections.iter().filter(move |c| c.kind == kind)
    }
}

/// What to do next, as [`Discovery::poll`] says it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Step {
    /// Send this request, then give the status and body of the reply to
    /// [`handle_response`](Discovery::handle_response), or a redirect to
    /// [`handle_redirect`](Discovery::handle_redirect).
    Send(Request),
    /// The server redirected to this address. Call [`follow`](Discovery::follow) to send the
    /// same request there, or [`stop`](Discovery::stop) to give up. Whether to follow it, to
    /// another host especially, and whether to send your credentials there, is yours to
    /// decide.
    Redirect(Uri),
    /// Discovery is over. This is what it found.
    Done(Discovered),
}

/// Why a reply ended discovery.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The server refused the credentials (401).
    #[error("the server refused the credentials")]
    Unauthorized,
    /// The server forbids the request (403): the credentials are good but not enough.
    #[error("the server forbids the request")]
    Forbidden,
    /// The server answered with a status that is neither a success nor a refusal. A redirect
    /// that was not passed to [`handle_redirect`](Discovery::handle_redirect) is this too.
    #[error("the server answered {0}")]
    Status(u16),
    /// A success whose body was not a multistatus.
    #[error("the reply is not a multistatus")]
    InvalidResponse(#[source] crate::Error),
    /// A redirect's address is not a web address.
    #[error("not a usable redirect address: {0}")]
    InvalidLocation(String),
    /// A request was redirected more than five times.
    #[error("too many redirects")]
    TooManyRedirects,
    /// A method was called when discovery was not waiting for it.
    #[error("{0}")]
    OutOfOrder(&'static str),
}

/// The discovery state machine. See the [module docs](self) for the loop to drive it with.
#[derive(Debug)]
pub struct Discovery {
    endpoint: Uri,
    until: Until,
    origin: Origin,
    kinds: Vec<HomeSetKind>,
    state: State,
    found: Discovered,
}

#[derive(Debug)]
enum Stage {
    /// The endpoint, to be asked for the principal and the home sets.
    Endpoint,
    /// The principal, to be asked for the home sets the endpoint did not name.
    Principal(Vec<HomeSetKind>),
    /// A home set, to be listed; the rest are still to list.
    Listing(HomeSetKind, VecDeque<(HomeSetKind, Uri)>),
}

#[derive(Debug)]
enum State {
    /// A request for `stage`, to be sent to `target`, or sent and awaiting its reply.
    Request {
        stage: Stage,
        target: Uri,
        redirects: u8,
    },
    /// The request for `stage` was redirected to `to`; awaiting the caller's decision.
    Redirect {
        stage: Stage,
        to: Uri,
        redirects: u8,
    },
    /// Nothing more to ask.
    Done,
}

impl Discovery {
    /// Starts discovery from `endpoint`, an absolute URL. By default it looks for both the
    /// calendars and the address books, and goes as far as [`Until::Collections`], staying
    /// on the endpoint's [`Origin::Same`] origin.
    #[must_use]
    pub fn new(endpoint: Uri) -> Self {
        Discovery {
            state: State::Request {
                stage: Stage::Endpoint,
                target: endpoint.clone(),
                redirects: 0,
            },
            endpoint,
            until: Until::Collections,
            origin: Origin::default(),
            kinds: Vec::new(),
            found: Discovered::default(),
        }
    }

    /// Sets how far discovery goes. The default is [`Until::Collections`].
    #[must_use]
    pub fn until(mut self, until: Until) -> Self {
        self.until = until;
        self
    }

    /// Looks for home sets of this kind. Call it once for each kind wanted. With no call,
    /// both kinds are looked for. It has no effect with [`Until::Principal`].
    #[must_use]
    pub fn home_set(mut self, kind: HomeSetKind) -> Self {
        if !self.kinds.contains(&kind) {
            self.kinds.push(kind);
        }
        self
    }

    /// Sets which hosts discovery may follow an href to. The default is [`Origin::Same`].
    #[must_use]
    pub fn origin(mut self, origin: Origin) -> Self {
        self.origin = origin;
        self
    }

    /// What to do next.
    ///
    /// It gives the same answer, building the same request again, until you call
    /// [`handle_response`](Discovery::handle_response), [`handle_redirect`](Discovery::handle_redirect)
    /// or [`follow`](Discovery::follow). Once discovery is over, because it has found what it
    /// was asked for, because a reply was an [`Error`], or because you called
    /// [`stop`](Discovery::stop), it is [`Step::Done`] with what was found so far.
    #[must_use]
    pub fn poll(&mut self) -> Step {
        match &self.state {
            State::Request { stage, target, .. } => Step::Send(self.request(stage, target)),
            State::Redirect { to, .. } => Step::Redirect(to.clone()),
            State::Done => Step::Done(self.found.clone()),
        }
    }

    /// Takes the reply to the request from [`poll`](Discovery::poll): its HTTP status and its
    /// body.
    ///
    /// An error ends discovery, and [`poll`](Discovery::poll) then gives what was found before
    /// it. For a redirect, use [`handle_redirect`](Discovery::handle_redirect) instead; a 3xx
    /// passed here is an [`Error::Status`].
    ///
    /// # Errors
    ///
    /// Fails when the reply is a refusal ([`Error::Unauthorized`] for 401,
    /// [`Error::Forbidden`] for 403), another failing status ([`Error::Status`]), or a success
    /// whose body is not a multistatus ([`Error::InvalidResponse`]). Fails with
    /// [`Error::OutOfOrder`], and changes nothing, when no reply is expected.
    pub fn handle_response(&mut self, status: u16, body: &[u8]) -> Result<(), Error> {
        match std::mem::replace(&mut self.state, State::Done) {
            State::Request { stage, target, .. } => {
                let reply = read(status, body)?;
                match stage {
                    Stage::Endpoint => self.endpoint_replied(&reply),
                    Stage::Principal(missing) => {
                        for kind in missing {
                            self.name_home_sets(kind, &reply, &target);
                        }
                        self.home_sets_known();
                    }
                    Stage::Listing(kind, rest) => {
                        self.listed(kind, &reply, &target);
                        self.list_next(rest);
                    }
                }
                Ok(())
            }
            other => {
                self.state = other;
                Err(Error::OutOfOrder("no reply is expected"))
            }
        }
    }

    /// Takes the `Location` header of a redirect (301, 302, 303, 307 or 308) in answer to the
    /// request from [`poll`](Discovery::poll). The next [`poll`](Discovery::poll) is then
    /// [`Step::Redirect`] with the address to go to, a relative one resolved against the
    /// address that was asked.
    ///
    /// # Errors
    ///
    /// Fails with [`Error::InvalidLocation`], which ends discovery, when `location` is not an
    /// `http` or `https` address, and with [`Error::OutOfOrder`], changing nothing, when no
    /// reply is expected.
    pub fn handle_redirect(&mut self, location: &str) -> Result<(), Error> {
        match std::mem::replace(&mut self.state, State::Done) {
            State::Request {
                stage,
                target,
                redirects,
            } => {
                let to = join(&target, location, false)
                    .ok_or_else(|| Error::InvalidLocation(location.to_owned()))?;
                self.state = State::Redirect {
                    stage,
                    to,
                    redirects,
                };
                Ok(())
            }
            other => {
                self.state = other;
                Err(Error::OutOfOrder("no reply is expected"))
            }
        }
    }

    /// Sends the request that was redirected to `uri`, usually the one [`Step::Redirect`]
    /// gave. The request is the same, method and body, only the address differs.
    ///
    /// When it is the first request, to the endpoint, `uri` becomes the endpoint: the origin
    /// that [`Origin::Same`] holds discovery to is then `uri`'s.
    ///
    /// # Errors
    ///
    /// Fails, and ends discovery, with [`Error::TooManyRedirects`] after five redirects of one
    /// request, and with [`Error::InvalidLocation`] when `uri` is not an `http` or `https`
    /// address. Fails with [`Error::OutOfOrder`], changing nothing, when no redirect is
    /// waiting.
    pub fn follow(&mut self, uri: Uri) -> Result<(), Error> {
        match std::mem::replace(&mut self.state, State::Done) {
            State::Redirect {
                stage, redirects, ..
            } => {
                if redirects >= MAX_REDIRECTS {
                    return Err(Error::TooManyRedirects);
                }
                if !is_web(&uri) {
                    return Err(Error::InvalidLocation(uri.to_string()));
                }
                if matches!(stage, Stage::Endpoint) {
                    self.endpoint = uri.clone();
                }
                self.state = State::Request {
                    stage,
                    target: uri,
                    redirects: redirects + 1,
                };
                Ok(())
            }
            other => {
                self.state = other;
                Err(Error::OutOfOrder("no redirect is waiting"))
            }
        }
    }

    /// Ends discovery now, for example when you refuse a redirect. The next
    /// [`poll`](Discovery::poll) is [`Step::Done`] with what was found so far.
    pub fn stop(&mut self) {
        self.state = State::Done;
    }

    /// The principal, once the endpoint's reply has been read. It stays known when a later
    /// reply fails.
    #[must_use]
    pub fn principal(&self) -> Option<&Uri> {
        self.found.principal.as_ref()
    }

    /// The kinds of home set asked for: both, unless some were chosen.
    fn kinds(&self) -> Vec<HomeSetKind> {
        if self.kinds.is_empty() {
            vec![HomeSetKind::Calendar, HomeSetKind::AddressBook]
        } else {
            self.kinds.clone()
        }
    }

    /// The request for `stage`, to be sent to `target`.
    fn request(&self, stage: &Stage, target: &Uri) -> Request {
        let propfind = Propfind::new(target.to_string());
        match stage {
            Stage::Endpoint => {
                let mut propfind = propfind.property(PropertyName::CURRENT_USER_PRINCIPAL);
                if self.until != Until::Principal {
                    propfind =
                        propfind.properties(self.kinds().into_iter().map(HomeSetKind::property));
                }
                propfind.build()
            }
            Stage::Principal(missing) => propfind
                .properties(missing.iter().copied().map(HomeSetKind::property))
                .build(),
            Stage::Listing(..) => propfind
                .depth(Depth::One)
                .properties([
                    PropertyName::RESOURCETYPE,
                    PropertyName::DISPLAYNAME,
                    PropertyName::CALENDAR_COLOR,
                ])
                .build(),
        }
    }

    fn endpoint_replied(&mut self, reply: &Multistatus) {
        let endpoint = self.endpoint.clone();
        self.found.principal = reply
            .current_user_principal()
            .and_then(|href| self.resolve(&endpoint, href, false));
        if self.until == Until::Principal {
            return;
        }
        let mut missing = Vec::new();
        for kind in self.kinds() {
            if !self.name_home_sets(kind, reply, &endpoint) {
                missing.push(kind);
            }
        }
        match self.found.principal.clone() {
            Some(principal) if !missing.is_empty() => {
                self.state = State::Request {
                    stage: Stage::Principal(missing),
                    target: principal,
                    redirects: 0,
                };
            }
            _ => self.home_sets_known(),
        }
    }

    /// Records the home sets `reply` names for `kind`, and says whether it named any.
    fn name_home_sets(&mut self, kind: HomeSetKind, reply: &Multistatus, base: &Uri) -> bool {
        let hrefs = reply.home_sets(kind);
        let mut urls: Vec<Uri> = Vec::new();
        for href in &hrefs {
            if let Some(url) = self.resolve(base, href, true)
                && !urls.contains(&url)
            {
                urls.push(url);
            }
        }
        *self.slot(kind) = urls;
        !hrefs.is_empty()
    }

    fn slot(&mut self, kind: HomeSetKind) -> &mut Vec<Uri> {
        match kind {
            HomeSetKind::Calendar => &mut self.found.calendar_home_sets,
            HomeSetKind::AddressBook => &mut self.found.address_book_home_sets,
        }
    }

    fn home_sets_known(&mut self) {
        if self.until == Until::HomeSets {
            return;
        }
        let mut queue = VecDeque::new();
        for kind in self.kinds() {
            let mut urls = self.found.home_sets(kind).to_vec();
            if urls.is_empty() {
                // A server that names no home set is read as if the endpoint were it.
                urls.extend(self.resolve(&self.endpoint, self.endpoint.path(), true));
                self.slot(kind).clone_from(&urls);
            }
            queue.extend(urls.into_iter().map(|url| (kind, url)));
        }
        self.list_next(queue);
    }

    fn list_next(&mut self, mut queue: VecDeque<(HomeSetKind, Uri)>) {
        if let Some((kind, target)) = queue.pop_front() {
            self.state = State::Request {
                stage: Stage::Listing(kind, queue),
                target,
                redirects: 0,
            };
        }
    }

    fn listed(&mut self, kind: HomeSetKind, listing: &Multistatus, base: &Uri) {
        for href in listing.collection_hrefs(kind) {
            let Some(url) = self.resolve(base, href, true) else {
                continue;
            };
            if self.found.collections.iter().any(|c| c.url == url) {
                continue;
            }
            let response = listing.get(href);
            let text = |name: &PropertyName| {
                response
                    .and_then(|r| r.value(name))
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            };
            self.found.collections.push(Collection {
                kind,
                display_name: text(&PropertyName::DISPLAYNAME),
                color: text(&PropertyName::CALENDAR_COLOR),
                href: href.to_owned(),
                url,
            });
        }
    }

    /// The URL an href names in a reply from `base`, if the [`Origin`] allows it. See [`join`].
    fn resolve(&self, base: &Uri, href: &str, collection: bool) -> Option<Uri> {
        let uri = join(base, href, collection)?;
        let allowed = match self.origin {
            Origin::Any => true,
            Origin::Same => origin(&uri) == origin(&self.endpoint),
        };
        allowed.then_some(uri)
    }
}

/// The URL `href` names in a reply from `base`: a path on `base`'s origin, or a URL. A space in
/// it is written `%20`. `None` for what is not a web URL. With `collection`, a trailing slash is
/// added.
fn join(base: &Uri, href: &str, collection: bool) -> Option<Uri> {
    let href = href.trim();
    if href.is_empty() {
        return None;
    }
    let mut text = if href.contains("://") {
        href.to_owned()
    } else if let Some(rest) = href.strip_prefix("//") {
        format!("{}://{rest}", base.scheme_str()?)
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
    is_web(&uri).then_some(uri)
}

/// Whether `uri` is an `http` or `https` URL with a host.
fn is_web(uri: &Uri) -> bool {
    uri.authority().is_some() && matches!(uri.scheme_str(), Some("http" | "https"))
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

fn read(status: u16, body: &[u8]) -> Result<Multistatus, Error> {
    match status {
        401 => Err(Error::Unauthorized),
        403 => Err(Error::Forbidden),
        200..=299 => Multistatus::from_bytes(body).map_err(Error::InvalidResponse),
        other => Err(Error::Status(other)),
    }
}
