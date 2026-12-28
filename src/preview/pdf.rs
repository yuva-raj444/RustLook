//! PDF pages rendered by the PDF engine built into Windows.
use super::image::{self, Picture};
use std::path::Path;
use windows::{
    core::{Result, HSTRING},
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::{
        StorageFile,
        Streams::{DataReader, InMemoryRandomAccessStream},
    },
};

/// Returns the page as a picture plus the total page count.
pub unsafe fn render(path: &Path, page: u32, max: (i32, i32)) -> Result<(Picture, u32)> {
    let (png, pages) = rasterise(path, page, max.1 as u32)?;
    Ok((image::load_bytes(&png, max)?, pages))
}

fn rasterise(path: &Path, page: u32, height: u32) -> Result<(Vec<u8>, u32)> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
    let document = PdfDocument::LoadFromFileAsync(&file)?.join()?;
    let options = PdfPageRenderOptions::new()?;
    let target = document.GetPage(page)?;
    let size = target.Size()?;
    let scale = (height as f32 / size.Height).min(2560.0 / size.Width);
    options.SetDestinationHeight(((size.Height * scale) as u32).max(1))?;
    options.SetDestinationWidth(((size.Width * scale) as u32).max(1))?;
    let stream = InMemoryRandomAccessStream::new()?;
    target
        .RenderWithOptionsToStreamAsync(&stream, &options)?
        .join()?;

    let length = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(length)?.join()?;
    let mut bytes = vec![0; length as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok((bytes, document.PageCount()?))
}
