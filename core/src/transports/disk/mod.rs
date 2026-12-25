mod block_copy;
mod drive_lister;
mod file_copy;
mod folder_sizes;
mod local_fs;

pub use block_copy::copy_file_in_blocks;
pub use drive_lister::{
    DriveInfo, DriveType, USUAL_BLOCK_BYTES, block_size, drive_kind, list_drives, read_drive,
    read_media,
};
pub use file_copy::{can_add_to, copy_file, flush_drive};
pub use folder_sizes::{DRIVE_FOLDERS, FolderSizes, SizedEntry, measure_folder};
pub use local_fs::{
    DeleteFailure, FreeSpace, create_folder, delete_permanently, drive_root, free_space,
    has_recycle_bin, list_folder, move_to_recycle_bin, read_entry, rename, to_long_path,
    user_folders,
};
