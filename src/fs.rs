use std::path::Path;

use futures::{Stream, StreamExt};
use tokio::{
    fs,
    io::{AsyncWriteExt, BufWriter},
};

use crate::error::Error;

/// Dedicated file system service for soundcloud-rs managing file stream writing.
pub struct FileService;

impl FileService {
    /// Writes an incoming byte stream into a file on disk, calling `on_progress` for each chunk.
    pub async fn write_stream_to_file<S, B, E, F>(
        output_path: &Path,
        mut stream: S,
        total_size: Option<u64>,
        mut on_progress: F,
    ) -> Result<u64, Error>
    where
        S: Stream<Item = Result<B, E>> + Unpin,
        B: AsRef<[u8]>,
        E: Into<Error>,
        F: FnMut(u64, Option<u64>),
    {
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent).await?;
        }
        let mut writer = BufWriter::new(fs::File::create(output_path).await?);
        let mut downloaded: u64 = 0;

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(Into::into)?;
            let slice = chunk.as_ref();
            writer.write_all(slice).await?;
            downloaded += slice.len() as u64;
            on_progress(downloaded, total_size);
        }

        writer.flush().await?;

        if let Some(expected) = total_size
            && expected > 0
            && downloaded < expected
        {
            return Err(Error::IncompleteDownload {
                received: downloaded,
                expected,
            });
        }

        Ok(downloaded)
    }
}
