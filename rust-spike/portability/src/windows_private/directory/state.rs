use super::*;
use std::io::Write;

impl PrivateDirectory {
    /// Replace a private state file by a same-directory, flushed temporary file. Readers
    /// holding an old no-delete-sharing handle cause replacement to fail, preserving it.
    /// Callers must serialize writers with the supervisor/startup lock. This is not a
    /// database transaction or a promise that a power loss cannot lose the rename.
    /// A crash may leave a private `.moss-state-*.tmp`; failed post-creation validation can
    /// leave an empty temporary. Opening state never consumes those files. Recovery must only
    /// use the named state file.
    pub fn replace_file(&self, name: &OsStr, bytes: &[u8]) -> io::Result<()> {
        let target = self.child_path(name)?;
        match open_file(&target) {
            Ok(file) => drop(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
        self.replace_unchecked(&target, bytes)
    }

    /// Like `replace_file`, but an existing target is replaced without checking its own ACL.
    /// A program that writes into this private directory (such as a login tool) creates files
    /// with inherited ACLs. The replacement renames over the name and never follows a link in
    /// the target, and the new file is private.
    pub fn replace_file_any(&self, name: &OsStr, bytes: &[u8]) -> io::Result<()> {
        self.replace_unchecked(&self.child_path(name)?, bytes)
    }

    /// Read a regular, single-link file of at most `limit` bytes from this private directory.
    /// The directory's private ACL keeps other users out. The file's own ACL is not checked,
    /// but its owner must be this user. A reparse point or hard link is refused. Missing is
    /// `Ok(None)`.
    pub fn read_bounded(&self, name: &OsStr, limit: u64) -> io::Result<Option<Vec<u8>>> {
        use std::io::Read;
        let path = self.child_path(name)?;
        let file = match OpenOptions::new()
            .access_mode(GENERIC_READ)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        // SAFETY: FileInformation is POD; the handle stays open through the call.
        let mut info: FileInformation = unsafe { std::mem::zeroed() };
        check(unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) })?;
        if info.attributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0
            || info.links != 1
            || file.metadata()?.len() > limit
            || !owned_by_current_user(&file)?
        {
            return Err(refused(
                "not a plain, single-link file of this user within the size limit",
            ));
        }
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err(refused("file larger than the size limit"));
        }
        Ok(Some(bytes))
    }

    fn replace_unchecked(&self, target: &Path, bytes: &[u8]) -> io::Result<()> {
        // The private parent excludes other users. Same-user processes are trusted; callers
        // still need their lifecycle lock to avoid conflicting state updates.
        let temporary = self
            .path
            .join(format!(".moss-state-{:032x}.tmp", rand::random::<u128>()));
        let mut file = create_file(&temporary)?;
        let result = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = result.and_then(|()| {
            let source = wide(&temporary)?;
            let destination = wide(target)?;
            // SAFETY: both paths are NUL-terminated and in the pinned private parent.
            // MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH; never copy across volumes.
            check(unsafe { MoveFileExW(source.as_ptr(), destination.as_ptr(), 1 | 8) })
        });
        if result.is_err() {
            // Only remove this operation's exclusive-create temporary, never the old state.
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }
}
