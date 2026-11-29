//! The OAuth apps GitBerserker signs in with when the user gives none of their own. Both are public
//! clients (device flow, no client secret), so their ids are not secrets and ship in the program.
//! A fork can build with its own apps through the GITBERSERKER_GITHUB_CLIENT_ID and
//! GITBERSERKER_GITLAB_CLIENT_ID environment variables; an empty one counts as unset.

/// The GitHub OAuth App on github.com, with device flow on.
pub const BUILT_IN_GITHUB_CLIENT_ID: &str = match option_env!("GITBERSERKER_GITHUB_CLIENT_ID") {
    Some(id) if !id.is_empty() => id,
    _ => "Ov23liVRsqU1iZlGGRvo",
};

/// The non-confidential application on gitlab.com, with the api and write_repository scopes.
pub const BUILT_IN_GITLAB_CLIENT_ID: &str = match option_env!("GITBERSERKER_GITLAB_CLIENT_ID") {
    Some(id) if !id.is_empty() => id,
    _ => "e46fcd3d38c1bed68856db02b411e39cc067d2546b0cd594f668779596bf18f1",
};
