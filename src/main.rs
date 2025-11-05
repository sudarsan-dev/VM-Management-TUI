use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::{Backend, CrosstermBackend},
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap},
    Frame, Terminal,
};
use std::{error::Error, fs, io, path::PathBuf, process::Command, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Clone, PartialEq)]
enum InputField {
    IsoPath,
    CpuThreads,
    RamAmount,
    QcowPath,
    VmName,
}

#[derive(Debug, Clone)]
struct VmConfig {
    iso_path: String,
    cpu_threads: String,
    ram_amount: String,
    qcow_path: String,
    vm_name: String,
    use_gui: bool,
}

impl Default for VmConfig {
    fn default() -> Self {
        Self {
            iso_path: String::new(),
            cpu_threads: "2".to_string(),
            ram_amount: "2048".to_string(),
            qcow_path: String::new(),
            vm_name: String::new(),
            use_gui: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum MainMenuOption {
    Create,
    List,
    Start,
    Stop,
    Delete,
    Snapshot,
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
enum SnapshotMenuOption {
    Create,
    Restore,
    List,
    Delete,
    Back,
}

#[derive(Debug, Clone)]
struct VmInfo {
    name: String,
    path: PathBuf,
    is_running: bool,
}

#[derive(Debug, Clone)]
struct SnapshotInfo {
    vm_name: String,
    snapshot_name: String,
    path: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
enum AppState {
    MainMenu,
    Input,
    Creating,
    Success,
    Error(String),
    Confirm,
    ConfirmDelete,
    ListVMs,
    StartVMs,
    StopVMs,
    DeleteVMs,
    SnapshotMenu,
    CreateSnapshot,
    RestoreSnapshot,
    ListSnapshots,
    DeleteSnapshot,
    GuiSelection,
    SnapshotNameInput,
    HeadlessRunning(String),
}

struct App {
    config: VmConfig,
    current_field: InputField,
    current_input: String,
    state: AppState,
    field_list_state: ListState,
    main_menu_state: ListState,
    snapshot_menu_state: ListState,
    vm_list_state: ListState,
    snapshot_list_state: ListState,
    vms: Vec<VmInfo>,
    snapshots: Vec<SnapshotInfo>,
    progress: u16,
    should_quit: bool,
    vm_directory: PathBuf,
    snapshot_directory: PathBuf,
    selected_vm_for_action: Option<usize>,
    gui_selection_from_create: bool,
    gui_selection: bool,
    snapshot_name: String,
}

impl App {
    fn new() -> Self {
        let mut field_list_state = ListState::default();
        field_list_state.select(Some(0));

        let mut main_menu_state = ListState::default();
        main_menu_state.select(Some(0));

        let mut snapshot_menu_state = ListState::default();
        snapshot_menu_state.select(Some(0));

        let mut vm_list_state = ListState::default();
        vm_list_state.select(Some(0));

        let mut snapshot_list_state = ListState::default();
        snapshot_list_state.select(Some(0));

        let home_dir = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let vm_directory = home_dir.join("VMs");
        let snapshot_directory = home_dir.join("snapshots");

        // Create directories if they don't exist
        if !vm_directory.exists() {
            let _ = fs::create_dir_all(&vm_directory);
        }
        if !snapshot_directory.exists() {
            let _ = fs::create_dir_all(&snapshot_directory);
        }

        Self {
            config: VmConfig::default(),
            current_field: InputField::VmName,
            current_input: String::new(),
            state: AppState::MainMenu,
            field_list_state,
            main_menu_state,
            snapshot_menu_state,
            vm_list_state,
            snapshot_list_state,
            vms: Vec::new(),
            snapshots: Vec::new(),
            progress: 0,
            should_quit: false,
            vm_directory,
            snapshot_directory,
            selected_vm_for_action: None,
            gui_selection_from_create: false,
            gui_selection: true,
            snapshot_name: String::new(),
        }
    }

    fn get_main_menu_options(&self) -> Vec<MainMenuOption> {
        vec![
            MainMenuOption::Create,
            MainMenuOption::List,
            MainMenuOption::Start,
            MainMenuOption::Stop,
            MainMenuOption::Delete,
            MainMenuOption::Snapshot,
            MainMenuOption::Quit,
        ]
    }

    fn get_snapshot_menu_options(&self) -> Vec<SnapshotMenuOption> {
        vec![
            SnapshotMenuOption::Create,
            SnapshotMenuOption::Restore,
            SnapshotMenuOption::List,
            SnapshotMenuOption::Delete,
            SnapshotMenuOption::Back,
        ]
    }

    fn get_fields(&self) -> Vec<(InputField, &str, &str)> {
        vec![
            (InputField::VmName, "VM Name", &self.config.vm_name),
            (InputField::IsoPath, "ISO Path", &self.config.iso_path),
            (
                InputField::CpuThreads,
                "CPU Threads",
                &self.config.cpu_threads,
            ),
            (InputField::RamAmount, "RAM (MB)", &self.config.ram_amount),
            (InputField::QcowPath, "QCOW2 Path", &self.config.qcow_path),
        ]
    }

    fn scan_vms(&mut self) {
        self.vms.clear();

        if let Ok(entries) = fs::read_dir(&self.vm_directory) {
            for entry in entries.flatten() {
                if entry.path().is_file() {
                    if let Some(ext) = entry.path().extension() {
                        if ext == "qcow2" {
                            let name = entry
                                .path()
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();

                            let is_running = self.is_vm_running(&name);

                            self.vms.push(VmInfo {
                                name,
                                path: entry.path(),
                                is_running,
                            });
                        }
                    }
                }
            }
        }

        // Reset selection
        if !self.vms.is_empty() {
            self.vm_list_state.select(Some(0));
        } else {
            self.vm_list_state.select(None);
        }
    }

    fn scan_snapshots(&mut self) {
        self.snapshots.clear();

        if let Ok(entries) = fs::read_dir(&self.snapshot_directory) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    let vm_name = entry
                        .path()
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .to_string();

                    if let Ok(snapshot_entries) = fs::read_dir(entry.path()) {
                        for snapshot_entry in snapshot_entries.flatten() {
                            if snapshot_entry.path().is_file() {
                                if let Some(ext) = snapshot_entry.path().extension() {
                                    if ext == "qcow2" {
                                        let snapshot_name = snapshot_entry
                                            .path()
                                            .file_stem()
                                            .unwrap_or_default()
                                            .to_string_lossy()
                                            .to_string();

                                        self.snapshots.push(SnapshotInfo {
                                            vm_name: vm_name.clone(),
                                            snapshot_name,
                                            path: snapshot_entry.path(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Reset selection
        if !self.snapshots.is_empty() {
            self.snapshot_list_state.select(Some(0));
        } else {
            self.snapshot_list_state.select(None);
        }
    }

    fn is_vm_running(&self, vm_name: &str) -> bool {
        if let Ok(output) = Command::new("pgrep")
            .arg("-f")
            .arg(&format!("qemu.*-name.*{}", vm_name))
            .output()
        {
            !output.stdout.is_empty()
        } else {
            false
        }
    }

    fn start_vm(&mut self, vm_index: usize) {
        if let Some(vm) = self.vms.get(vm_index) {
            let qemu_cmd = if self.gui_selection {
                format!(
                    "qemu-system-x86_64 -enable-kvm -m 2048 -smp 2 -hda {} -name {} -display gtk &",
                    vm.path.display(),
                    vm.name
                )
            } else {
                format!(
                    "qemu-system-x86_64 -machine q35 -m 2048 -smp cpus=2 -cpu qemu64 \
                 -netdev user,id=n1,dns=8.8.8.8,hostfwd=tcp::2222-:22 \
                 -device virtio-net,netdev=n1 -hda {} -name {} -vnc :1 -daemonize",
                    vm.path.display(),
                    vm.name
                )
            };

            match Command::new("sh").arg("-c").arg(&qemu_cmd).spawn() {
                Ok(_) => {
                    if self.gui_selection {
                        self.state = AppState::Success;
                    } else {
                        self.state = AppState::HeadlessRunning(vm.name.clone());
                    }
                }
                Err(e) => {
                    self.state =
                        AppState::Error(format!("Failed to start VM '{}': {}", vm.name, e));
                }
            }
        }
    }

    fn stop_vm(&mut self, vm_index: usize) {
        if let Some(vm) = self.vms.get(vm_index) {
            let kill_cmd = format!("pkill -f 'qemu.*-name.*{}'", vm.name);

            match Command::new("sh").arg("-c").arg(&kill_cmd).output() {
                Ok(output) => {
                    if output.status.success() {
                        self.state = AppState::Success;
                    } else {
                        self.state = AppState::Error(format!("Failed to stop VM '{}'", vm.name));
                    }
                }
                Err(e) => {
                    self.state = AppState::Error(format!("Failed to stop VM '{}': {}", vm.name, e));
                }
            }
        }
    }

    fn delete_vm(&mut self, vm_index: usize) {
        if let Some(vm) = self.vms.get(vm_index) {
            // First stop the VM if it's running
            if vm.is_running {
                let kill_cmd = format!("pkill -f 'qemu.*-name.*{}'", vm.name);
                let _ = Command::new("sh").arg("-c").arg(&kill_cmd).output();
            }

            // Delete the QCOW2 file
            match fs::remove_file(&vm.path) {
                Ok(_) => {
                    // Also delete associated snapshots directory if it exists
                    let snapshot_dir = self.snapshot_directory.join(&vm.name);
                    if snapshot_dir.exists() {
                        let _ = fs::remove_dir_all(&snapshot_dir);
                    }
                    self.state = AppState::Success;
                    self.scan_vms(); // Refresh VM list
                }
                Err(e) => {
                    self.state =
                        AppState::Error(format!("Failed to delete VM '{}': {}", vm.name, e));
                }
            }
        }
    }

    fn create_snapshot(&mut self, vm_index: usize) {
        if let Some(vm) = self.vms.get(vm_index) {
            let vm_snapshot_dir = self.snapshot_directory.join(&vm.name);

            // Create VM-specific snapshot directory
            if let Err(e) = fs::create_dir_all(&vm_snapshot_dir) {
                self.state = AppState::Error(format!("Failed to create snapshot directory: {}", e));
                return;
            }

            let snapshot_path = vm_snapshot_dir.join(&format!("{}.qcow2", self.snapshot_name));

            let snapshot_cmd = format!("cp {} {}", vm.path.display(), snapshot_path.display());

            match Command::new("sh").arg("-c").arg(&snapshot_cmd).output() {
                Ok(output) => {
                    if output.status.success() {
                        self.state = AppState::Success;
                    } else {
                        let error = String::from_utf8_lossy(&output.stderr);
                        self.state =
                            AppState::Error(format!("Failed to create snapshot: {}", error));
                    }
                }
                Err(e) => {
                    self.state = AppState::Error(format!("Failed to create snapshot: {}", e));
                }
            }
        }
    }

    fn restore_snapshot(&mut self, snapshot_index: usize) {
        if let Some(snapshot) = self.snapshots.get(snapshot_index) {
            let vm_path = self
                .vm_directory
                .join(&format!("{}.qcow2", snapshot.vm_name));

            // Stop VM if running
            if self.is_vm_running(&snapshot.vm_name) {
                let kill_cmd = format!("pkill -f 'qemu.*-name.*{}'", snapshot.vm_name);
                let _ = Command::new("sh").arg("-c").arg(&kill_cmd).output();
            }

            let restore_cmd = format!("cp {} {}", snapshot.path.display(), vm_path.display());

            match Command::new("sh").arg("-c").arg(&restore_cmd).output() {
                Ok(output) => {
                    if output.status.success() {
                        self.state = AppState::Success;
                    } else {
                        let error = String::from_utf8_lossy(&output.stderr);
                        self.state =
                            AppState::Error(format!("Failed to restore snapshot: {}", error));
                    }
                }
                Err(e) => {
                    self.state = AppState::Error(format!("Failed to restore snapshot: {}", e));
                }
            }
        }
    }

    fn delete_snapshot(&mut self, snapshot_index: usize) {
        if let Some(snapshot) = self.snapshots.get(snapshot_index) {
            match fs::remove_file(&snapshot.path) {
                Ok(_) => {
                    self.state = AppState::Success;
                    self.scan_snapshots(); // Refresh snapshot list
                }
                Err(e) => {
                    self.state = AppState::Error(format!("Failed to delete snapshot: {}", e));
                }
            }
        }
    }

    fn handle_input(&mut self, key: KeyCode) {
        match self.state {
            AppState::MainMenu => match key {
                KeyCode::Up => {
                    let current = self.main_menu_state.selected().unwrap_or(0);
                    let options_len = self.get_main_menu_options().len();
                    let prev = if current == 0 {
                        options_len - 1
                    } else {
                        current - 1
                    };
                    self.main_menu_state.select(Some(prev));
                }
                KeyCode::Down => {
                    let current = self.main_menu_state.selected().unwrap_or(0);
                    let options_len = self.get_main_menu_options().len();
                    let next = (current + 1) % options_len;
                    self.main_menu_state.select(Some(next));
                }
                KeyCode::Enter => {
                    let selected = self.main_menu_state.selected().unwrap_or(0);
                    let options = self.get_main_menu_options();
                    match options.get(selected) {
                        Some(MainMenuOption::Create) => {
                            self.state = AppState::Input;
                            self.reset_create_form();
                        }
                        Some(MainMenuOption::List) => {
                            self.scan_vms();
                            self.state = AppState::ListVMs;
                        }
                        Some(MainMenuOption::Start) => {
                            self.scan_vms();
                            if !self.vms.is_empty() {
                                self.state = AppState::GuiSelection;
                                self.gui_selection = true;
                                self.gui_selection_from_create = false; // Add this line
                            } else {
                                self.state = AppState::StartVMs;
                            }
                        }
                        Some(MainMenuOption::Stop) => {
                            self.scan_vms();
                            self.state = AppState::StopVMs;
                        }
                        Some(MainMenuOption::Delete) => {
                            self.scan_vms();
                            self.state = AppState::DeleteVMs;
                        }
                        Some(MainMenuOption::Snapshot) => {
                            self.state = AppState::SnapshotMenu;
                        }
                        Some(MainMenuOption::Quit) => {
                            self.should_quit = true;
                        }
                        _ => {}
                    }
                }
                KeyCode::Esc | KeyCode::F(10) => {
                    self.should_quit = true;
                }
                _ => {}
            },
            AppState::SnapshotMenu => match key {
                KeyCode::Up => {
                    let current = self.snapshot_menu_state.selected().unwrap_or(0);
                    let options_len = self.get_snapshot_menu_options().len();
                    let prev = if current == 0 {
                        options_len - 1
                    } else {
                        current - 1
                    };
                    self.snapshot_menu_state.select(Some(prev));
                }
                KeyCode::Down => {
                    let current = self.snapshot_menu_state.selected().unwrap_or(0);
                    let options_len = self.get_snapshot_menu_options().len();
                    let next = (current + 1) % options_len;
                    self.snapshot_menu_state.select(Some(next));
                }
                KeyCode::Enter => {
                    let selected = self.snapshot_menu_state.selected().unwrap_or(0);
                    let options = self.get_snapshot_menu_options();
                    match options.get(selected) {
                        Some(SnapshotMenuOption::Create) => {
                            self.scan_vms();
                            self.state = AppState::CreateSnapshot;
                        }
                        Some(SnapshotMenuOption::Restore) => {
                            self.scan_snapshots();
                            self.state = AppState::RestoreSnapshot;
                        }
                        Some(SnapshotMenuOption::List) => {
                            self.scan_snapshots();
                            self.state = AppState::ListSnapshots;
                        }
                        Some(SnapshotMenuOption::Delete) => {
                            self.scan_snapshots();
                            self.state = AppState::DeleteSnapshot;
                        }
                        Some(SnapshotMenuOption::Back) => {
                            self.state = AppState::MainMenu;
                        }
                        _ => {}
                    }
                }
                KeyCode::Esc => {
                    self.state = AppState::MainMenu;
                }
                _ => {}
            },
            AppState::GuiSelection => match key {
                KeyCode::Up | KeyCode::Down => {
                    self.gui_selection = !self.gui_selection;
                }
                KeyCode::Enter => {
                    // Set the config based on selection
                    self.config.use_gui = self.gui_selection;

                    // Use the context flag to determine next state
                    if self.gui_selection_from_create {
                        self.state = AppState::Confirm;
                    } else {
                        self.state = AppState::StartVMs;
                    }
                }
                KeyCode::Esc => {
                    // Go back to previous state
                    if self.vms.is_empty() {
                        self.state = AppState::Input; // Back to create form
                    } else {
                        self.state = AppState::MainMenu;
                    }
                }
                _ => {}
            },
            AppState::SnapshotNameInput => match key {
                KeyCode::Char(c) => {
                    self.snapshot_name.push(c);
                }
                KeyCode::Backspace => {
                    self.snapshot_name.pop();
                }
                KeyCode::Enter => {
                    if !self.snapshot_name.is_empty() {
                        if let Some(vm_index) = self.selected_vm_for_action {
                            self.create_snapshot(vm_index);
                        }
                    }
                }
                KeyCode::Esc => {
                    self.state = AppState::CreateSnapshot;
                    self.snapshot_name.clear();
                }
                _ => {}
            },
            AppState::Success | AppState::Error(_) => self.handle_status_input(key),
            AppState::HeadlessRunning(_) => match key {
                KeyCode::Esc => {
                    self.state = AppState::MainMenu;
                }
                _ => {}
            },
            AppState::ListVMs => self.handle_vm_list_input(key),
            AppState::StartVMs => self.handle_start_vm_input(key),
            AppState::StopVMs => self.handle_stop_vm_input(key),
            AppState::DeleteVMs => self.handle_delete_vm_input(key),
            AppState::CreateSnapshot => self.handle_create_snapshot_input(key),
            AppState::RestoreSnapshot => self.handle_restore_snapshot_input(key),
            AppState::ListSnapshots => self.handle_list_snapshots_input(key),
            AppState::DeleteSnapshot => self.handle_delete_snapshot_input(key),
            AppState::Input => self.handle_form_input(key),
            AppState::Confirm => self.handle_confirm_input(key),
            AppState::ConfirmDelete => self.handle_confirm_delete_input(key),
            AppState::Success | AppState::Error(_) => self.handle_status_input(key),
            _ => {}
        }
    }

    fn handle_vm_list_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let prev = if current == 0 {
                        self.vms.len() - 1
                    } else {
                        current - 1
                    };
                    self.vm_list_state.select(Some(prev));
                }
            }
            KeyCode::Down => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let next = (current + 1) % self.vms.len();
                    self.vm_list_state.select(Some(next));
                }
            }
            KeyCode::Esc => {
                self.state = AppState::MainMenu;
            }
            _ => {}
        }
    }

    fn handle_start_vm_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let prev = if current == 0 {
                        self.vms.len() - 1
                    } else {
                        current - 1
                    };
                    self.vm_list_state.select(Some(prev));
                }
            }
            KeyCode::Down => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let next = (current + 1) % self.vms.len();
                    self.vm_list_state.select(Some(next));
                }
            }
            KeyCode::Enter => {
                if let Some(selected) = self.vm_list_state.selected() {
                    if selected < self.vms.len() {
                        self.start_vm(selected);
                    }
                }
            }
            KeyCode::Esc => {
                self.state = AppState::MainMenu;
            }
            _ => {}
        }
    }

    fn handle_stop_vm_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let prev = if current == 0 {
                        self.vms.len() - 1
                    } else {
                        current - 1
                    };
                    self.vm_list_state.select(Some(prev));
                }
            }
            KeyCode::Down => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let next = (current + 1) % self.vms.len();
                    self.vm_list_state.select(Some(next));
                }
            }
            KeyCode::Enter => {
                if let Some(selected) = self.vm_list_state.selected() {
                    if selected < self.vms.len() {
                        self.stop_vm(selected);
                    }
                }
            }
            KeyCode::Esc => {
                self.state = AppState::MainMenu;
            }
            _ => {}
        }
    }

    fn handle_delete_vm_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let prev = if current == 0 {
                        self.vms.len() - 1
                    } else {
                        current - 1
                    };
                    self.vm_list_state.select(Some(prev));
                }
            }
            KeyCode::Down => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let next = (current + 1) % self.vms.len();
                    self.vm_list_state.select(Some(next));
                }
            }
            KeyCode::Enter => {
                if let Some(selected) = self.vm_list_state.selected() {
                    if selected < self.vms.len() {
                        self.selected_vm_for_action = Some(selected);
                        self.state = AppState::ConfirmDelete;
                    }
                }
            }
            KeyCode::Esc => {
                self.state = AppState::MainMenu;
            }
            _ => {}
        }
    }

    fn handle_create_snapshot_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let prev = if current == 0 {
                        self.vms.len() - 1
                    } else {
                        current - 1
                    };
                    self.vm_list_state.select(Some(prev));
                }
            }
            KeyCode::Down => {
                if !self.vms.is_empty() {
                    let current = self.vm_list_state.selected().unwrap_or(0);
                    let next = (current + 1) % self.vms.len();
                    self.vm_list_state.select(Some(next));
                }
            }
            KeyCode::Enter => {
                if let Some(selected) = self.vm_list_state.selected() {
                    if selected < self.vms.len() {
                        self.selected_vm_for_action = Some(selected);
                        self.snapshot_name.clear();
                        self.state = AppState::SnapshotNameInput;
                    }
                }
            }
            KeyCode::Esc => {
                self.state = AppState::SnapshotMenu;
            }
            _ => {}
        }
    }

    fn handle_restore_snapshot_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up => {
                if !self.snapshots.is_empty() {
                    let current = self.snapshot_list_state.selected().unwrap_or(0);
                    let prev = if current == 0 {
                        self.snapshots.len() - 1
                    } else {
                        current - 1
                    };
                    self.snapshot_list_state.select(Some(prev));
                }
            }
            KeyCode::Down => {
                if !self.snapshots.is_empty() {
                    let current = self.snapshot_list_state.selected().unwrap_or(0);
                    let next = (current + 1) % self.snapshots.len();
                    self.snapshot_list_state.select(Some(next));
                }
            }
            KeyCode::Enter => {
                if let Some(selected) = self.snapshot_list_state.selected() {
                    if selected < self.snapshots.len() {
                        self.restore_snapshot(selected);
                    }
                }
            }
            KeyCode::Esc => {
                self.state = AppState::SnapshotMenu;
            }
            _ => {}
        }
    }

    fn handle_list_snapshots_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up => {
                if !self.snapshots.is_empty() {
                    let current = self.snapshot_list_state.selected().unwrap_or(0);
                    let prev = if current == 0 {
                        self.snapshots.len() - 1
                    } else {
                        current - 1
                    };
                    self.snapshot_list_state.select(Some(prev));
                }
            }
            KeyCode::Down => {
                if !self.snapshots.is_empty() {
                    let current = self.snapshot_list_state.selected().unwrap_or(0);
                    let next = (current + 1) % self.snapshots.len();
                    self.snapshot_list_state.select(Some(next));
                }
            }
            KeyCode::Esc => {
                self.state = AppState::SnapshotMenu;
            }
            _ => {}
        }
    }

    fn handle_delete_snapshot_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Up => {
                if !self.snapshots.is_empty() {
                    let current = self.snapshot_list_state.selected().unwrap_or(0);
                    let prev = if current == 0 {
                        self.snapshots.len() - 1
                    } else {
                        current - 1
                    };
                    self.snapshot_list_state.select(Some(prev));
                }
            }
            KeyCode::Down => {
                if !self.snapshots.is_empty() {
                    let current = self.snapshot_list_state.selected().unwrap_or(0);
                    let next = (current + 1) % self.snapshots.len();
                    self.snapshot_list_state.select(Some(next));
                }
            }
            KeyCode::Enter => {
                if let Some(selected) = self.snapshot_list_state.selected() {
                    if selected < self.snapshots.len() {
                        self.delete_snapshot(selected);
                    }
                }
            }
            KeyCode::Esc => {
                self.state = AppState::SnapshotMenu;
            }
            _ => {}
        }
    }

    fn handle_form_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Char(c) => {
                self.current_input.push(c);
            }
            KeyCode::Backspace => {
                self.current_input.pop();
            }
            KeyCode::Enter => {
                self.save_current_field();
                self.next_field();
            }
            KeyCode::Tab => {
                self.save_current_field();
                self.next_field();
            }
            KeyCode::Up => {
                self.save_current_field();
                self.prev_field();
            }
            KeyCode::Down => {
                self.save_current_field();
                self.next_field();
            }
            KeyCode::F(5) => {
                if self.validate_config() {
                    self.state = AppState::GuiSelection;
                    self.gui_selection = true; // Default to GUI
                    self.gui_selection_from_create = true; // Add this line
                }
            }
            KeyCode::Esc => {
                self.state = AppState::MainMenu;
            }
            _ => {}
        }
    }

    fn handle_confirm_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                self.state = AppState::Creating;
                self.progress = 0;
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                self.state = AppState::Input;
            }
            _ => {}
        }
    }

    fn handle_confirm_delete_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                if let Some(vm_index) = self.selected_vm_for_action {
                    self.delete_vm(vm_index);
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                self.state = AppState::DeleteVMs;
            }
            _ => {}
        }
    }

    fn handle_status_input(&mut self, key: KeyCode) {
        match key {
            KeyCode::Enter | KeyCode::Esc => {
                self.state = AppState::MainMenu;
            }
            KeyCode::Char('r') | KeyCode::Char('R') => match self.state {
                AppState::Success => self.state = AppState::MainMenu,
                AppState::Error(_) => self.reset_create_form(),
                _ => {}
            },
            _ => {}
        }
    }

    fn save_current_field(&mut self) {
        match self.current_field {
            InputField::VmName => {
                self.config.vm_name = self.current_input.clone();
                // Auto-generate qcow path if empty
                if self.config.qcow_path.is_empty() && !self.config.vm_name.is_empty() {
                    self.config.qcow_path = self
                        .vm_directory
                        .join(&format!("{}.qcow2", self.config.vm_name))
                        .to_string_lossy()
                        .to_string();
                }
            }
            InputField::IsoPath => self.config.iso_path = self.current_input.clone(),
            InputField::CpuThreads => self.config.cpu_threads = self.current_input.clone(),
            InputField::RamAmount => self.config.ram_amount = self.current_input.clone(),
            InputField::QcowPath => self.config.qcow_path = self.current_input.clone(),
        }
    }

    fn next_field(&mut self) {
        let current_index = self.field_list_state.selected().unwrap_or(0);
        let fields_len = 5; // We have 5 fields
        let next_index = (current_index + 1) % fields_len;

        self.field_list_state.select(Some(next_index));

        // Update current field based on index
        self.current_field = match next_index {
            0 => InputField::VmName,
            1 => InputField::IsoPath,
            2 => InputField::CpuThreads,
            3 => InputField::RamAmount,
            4 => InputField::QcowPath,
            _ => InputField::VmName,
        };

        // Update current input
        self.current_input = match self.current_field {
            InputField::VmName => self.config.vm_name.clone(),
            InputField::IsoPath => self.config.iso_path.clone(),
            InputField::CpuThreads => self.config.cpu_threads.clone(),
            InputField::RamAmount => self.config.ram_amount.clone(),
            InputField::QcowPath => self.config.qcow_path.clone(),
        };
    }

    fn prev_field(&mut self) {
        let current_index = self.field_list_state.selected().unwrap_or(0);
        let fields_len = 5; // We have 5 fields
        let prev_index = if current_index == 0 {
            fields_len - 1
        } else {
            current_index - 1
        };

        self.field_list_state.select(Some(prev_index));

        // Update current field based on index
        self.current_field = match prev_index {
            0 => InputField::VmName,
            1 => InputField::IsoPath,
            2 => InputField::CpuThreads,
            3 => InputField::RamAmount,
            4 => InputField::QcowPath,
            _ => InputField::VmName,
        };

        // Update current input
        self.current_input = match self.current_field {
            InputField::VmName => self.config.vm_name.clone(),
            InputField::IsoPath => self.config.iso_path.clone(),
            InputField::CpuThreads => self.config.cpu_threads.clone(),
            InputField::RamAmount => self.config.ram_amount.clone(),
            InputField::QcowPath => self.config.qcow_path.clone(),
        };
    }

    fn validate_config(&self) -> bool {
        !self.config.vm_name.is_empty()
            && !self.config.iso_path.is_empty()
            && !self.config.qcow_path.is_empty()
            && self.config.cpu_threads.parse::<u32>().is_ok()
            && self.config.ram_amount.parse::<u32>().is_ok()
    }

    fn reset_create_form(&mut self) {
        self.config = VmConfig::default();
        self.current_field = InputField::VmName;
        self.current_input = String::new();
        self.state = AppState::Input;
        self.field_list_state.select(Some(0));
        self.progress = 0;
    }

    fn create_vm(&mut self) {
        // Create QCOW2 disk image
        let qcow_cmd = format!("qemu-img create -f qcow2 {} 20G", self.config.qcow_path);

        match Command::new("sh").arg("-c").arg(&qcow_cmd).output() {
            Ok(output) => {
                if !output.status.success() {
                    let error = String::from_utf8_lossy(&output.stderr);
                    self.state =
                        AppState::Error(format!("Failed to create QCOW2 image: {}", error));
                    return;
                }
            }
            Err(e) => {
                self.state = AppState::Error(format!("Failed to execute qemu-img: {}", e));
                return;
            }
        }

        // Launch VM with QEMU
        let qemu_cmd = if self.config.use_gui {
            format!(
                "qemu-system-x86_64 -enable-kvm -m {} -smp {} -boot d -cdrom {} -hda {} -name {} -display gtk &",
                self.config.ram_amount,
                self.config.cpu_threads,
                self.config.iso_path,
                self.config.qcow_path,
                self.config.vm_name
            )
        } else {
            format!(
                "qemu-system-x86_64 -machine q35 -m {} -smp cpus={} -cpu qemu64 -netdev user,id=n1,dns=8.8.8.8,hostfwd=tcp::2222-:22 -device virtio-net,netdev=n1 -cdrom {} -hda {} -name {} -vnc :1 -daemonize",
                self.config.ram_amount,
                self.config.cpu_threads,
                self.config.iso_path,
                self.config.qcow_path,
                self.config.vm_name
            )
        };

        match Command::new("sh").arg("-c").arg(&qemu_cmd).spawn() {
            Ok(_) => {
                if self.config.use_gui {
                    self.state = AppState::Success;
                } else {
                    self.state = AppState::HeadlessRunning(self.config.vm_name.clone());
                }
            }
            Err(e) => {
                self.state = AppState::Error(format!("Failed to launch QEMU: {}", e));
            }
        }
    }

    fn update_progress(&mut self) {
        if self.state == AppState::Creating {
            self.progress = (self.progress + 5) % 101;
            if self.progress == 100 {
                self.create_vm();
            }
        }
    }
}

fn main() -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new();
    let res = run_app(&mut terminal, &mut app);

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    if let Err(err) = res {
        println!("{:?}", err)
    }

    Ok(())
}

fn run_app<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> Result<()> {
    let tick_rate = Duration::from_millis(100);
    let mut last_tick = std::time::Instant::now();

    loop {
        terminal.draw(|f| ui(f, app))?;

        let timeout = tick_rate
            .checked_sub(last_tick.elapsed())
            .unwrap_or_else(|| Duration::from_secs(0));

        if crossterm::event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    app.handle_input(key.code);
                }
            }
        }

        if last_tick.elapsed() >= tick_rate {
            app.update_progress();
            last_tick = std::time::Instant::now();
        }

        if app.should_quit {
            break;
        }
    }

    Ok(())
}

fn ui(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(3),
        ])
        .split(f.size());

    // Title
    let title = Paragraph::new("🖥️  QEMU VM Manager")
        .style(
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        );
    f.render_widget(title, chunks[0]);

    // Main content
    match &app.state {
        AppState::MainMenu => render_main_menu(f, app, chunks[1]),
        AppState::Input => render_input_form(f, app, chunks[1]),
        AppState::Confirm => render_confirm_dialog(f, app, chunks[1]),
        AppState::ConfirmDelete => render_confirm_delete_dialog(f, app, chunks[1]),
        AppState::Creating => render_progress(f, app, chunks[1]),
        AppState::Success => render_success(f, app, chunks[1]),
        AppState::Error(msg) => render_error(f, app, chunks[1], msg),
        AppState::ListVMs => render_vm_list(f, app, chunks[1], "VM List", false),
        AppState::StartVMs => render_vm_list(f, app, chunks[1], "Start VM", true),
        AppState::StopVMs => render_vm_list(f, app, chunks[1], "Stop VM", true),
        AppState::DeleteVMs => render_vm_list(f, app, chunks[1], "Delete VM (⚠️ Permanent)", true),
        AppState::SnapshotMenu => render_snapshot_menu(f, app, chunks[1]),
        AppState::CreateSnapshot => {
            render_vm_list(f, app, chunks[1], "Select VM for Snapshot", true)
        }
        AppState::RestoreSnapshot => {
            render_snapshot_list(f, app, chunks[1], "Restore Snapshot", true)
        }
        AppState::ListSnapshots => render_snapshot_list(f, app, chunks[1], "Snapshots", false),
        AppState::DeleteSnapshot => {
            render_snapshot_list(f, app, chunks[1], "Delete Snapshot", true)
        }
        AppState::GuiSelection => render_gui_selection(f, app, chunks[1]),
        AppState::SnapshotNameInput => render_snapshot_name_input(f, app, chunks[1]),
        AppState::HeadlessRunning(vm_name) => render_headless_running(f, app, chunks[1], vm_name), // Add this line
    }

    // Help bar
    let help_text = match &app.state {
        AppState::MainMenu => "↑↓: Navigate | Enter: Select | F10: Quit",
        AppState::Input => {
            "Tab/↑↓: Navigate | Enter: Next field | F5: Create VM | Esc: Back to menu"
        }
        AppState::Confirm => "Y: Yes | N: No | Esc: Cancel",
        AppState::ConfirmDelete => "Y: Delete VM | N: Cancel | Esc: Cancel",
        AppState::Success | AppState::Error(_) => "Enter: Back to menu | R: Reset",
        AppState::Creating => "Creating VM...",
        AppState::ListVMs => "↑↓: Navigate | Esc: Back to menu",
        AppState::StartVMs => "↑↓: Navigate | Enter: Start VM | Esc: Back to menu",
        AppState::StopVMs => "↑↓: Navigate | Enter: Stop VM | Esc: Back to menu",
        AppState::DeleteVMs => "↑↓: Navigate | Enter: Delete VM | Esc: Back to menu",
        AppState::SnapshotMenu => "↑↓: Navigate | Enter: Select | Esc: Back to menu",
        AppState::CreateSnapshot => "↑↓: Navigate | Enter: Create Snapshot | Esc: Back",
        AppState::RestoreSnapshot => "↑↓: Navigate | Enter: Restore | Esc: Back",
        AppState::ListSnapshots => "↑↓: Navigate | Esc: Back",
        AppState::DeleteSnapshot => "↑↓: Navigate | Enter: Delete | Esc: Back",
        AppState::SnapshotNameInput => "Type snapshot name | Enter: Create | Esc: Cancel",
        AppState::HeadlessRunning(_) => {
            "VM running with VNC - Connect with: vncviewer localhost:5901 | Esc: Back to menu"
        } // Add this line
        AppState::GuiSelection => {
            "↑↓: Toggle GUI/Headless | Enter: Continue | Esc: Back to previous"
        }
        AppState::SnapshotNameInput => "Type snapshot name | Enter: Create | Esc: Cancel",
    };

    let help = Paragraph::new(help_text)
        .style(Style::default().fg(Color::Yellow))
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        );
    f.render_widget(help, chunks[2]);
}

fn render_main_menu(f: &mut Frame, app: &App, area: Rect) {
    let options = vec![
        "🆕 Create VM",
        "📋 List VMs",
        "▶️  Start VM",
        "⏹️  Stop VM",
        "🗑️  Delete VM",
        "📸 Snapshots",
        "🚪 Quit",
    ];

    let items: Vec<ListItem> = options
        .iter()
        .enumerate()
        .map(|(i, option)| {
            let style = if Some(i) == app.main_menu_state.selected() {
                Style::default().fg(Color::Black).bg(Color::Cyan)
            } else {
                Style::default().fg(Color::White)
            };

            ListItem::new(*option).style(style)
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title("Main Menu")
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        )
        .highlight_style(Style::default().fg(Color::Black).bg(Color::Cyan));

    f.render_stateful_widget(list, area, &mut app.main_menu_state.clone());
}

fn render_snapshot_menu(f: &mut Frame, app: &App, area: Rect) {
    let options = vec![
        "📸 Create Snapshot",
        "🔄 Restore Snapshot",
        "📋 List Snapshots",
        "🗑️  Delete Snapshot",
        "🔙 Back to Main Menu",
    ];

    let items: Vec<ListItem> = options
        .iter()
        .enumerate()
        .map(|(i, option)| {
            let style = if Some(i) == app.snapshot_menu_state.selected() {
                Style::default().fg(Color::Black).bg(Color::Cyan)
            } else {
                Style::default().fg(Color::White)
            };

            ListItem::new(*option).style(style)
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title("Snapshot Management")
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        )
        .highlight_style(Style::default().fg(Color::Black).bg(Color::Cyan));

    f.render_stateful_widget(list, area, &mut app.snapshot_menu_state.clone());
}

fn render_gui_selection(f: &mut Frame, app: &App, area: Rect) {
    let options = vec![
        if app.gui_selection {
            "✅ GUI Mode"
        } else {
            "⬜ GUI Mode"
        },
        if !app.gui_selection {
            "✅ Headless Mode (SSH)"
        } else {
            "⬜ Headless Mode (SSH)"
        },
    ];

    let text = vec![
        Line::from(""),
        Line::from(Span::styled(
            "Select VM Display Mode:",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(options[0]),
        Line::from("  └─ VM will open with graphical interface"),
        Line::from(""),
        Line::from(options[1]),
        Line::from("  └─ VM will run headless, accessible via SSH on port 2222"),
        Line::from(""),
        Line::from(Span::styled(
            "Use ↑↓ to toggle, Enter to continue",
            Style::default().fg(Color::Yellow),
        )),
    ];

    let paragraph = Paragraph::new(text)
        .block(
            Block::default()
                .title("Display Mode Selection")
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        )
        .alignment(Alignment::Left);

    f.render_widget(paragraph, area);
}

fn render_snapshot_name_input(f: &mut Frame, app: &App, area: Rect) {
    let vm_name = if let Some(vm_index) = app.selected_vm_for_action {
        if let Some(vm) = app.vms.get(vm_index) {
            &vm.name
        } else {
            "Unknown"
        }
    } else {
        "Unknown"
    };

    let text = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "Creating snapshot for VM: ",
                Style::default().fg(Color::Cyan),
            ),
            Span::styled(
                vm_name,
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("Snapshot name: ", Style::default().fg(Color::White)),
            Span::styled(&app.snapshot_name, Style::default().fg(Color::Green)),
        ]),
        Line::from(""),
        Line::from("Enter a name for the snapshot and press Enter to create."),
    ];

    let paragraph = Paragraph::new(text)
        .block(
            Block::default()
                .title("Create Snapshot")
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        )
        .alignment(Alignment::Left);

    f.render_widget(paragraph, area);
}

fn render_snapshot_list(f: &mut Frame, app: &App, area: Rect, title: &str, _show_action: bool) {
    if app.snapshots.is_empty() {
        let no_snapshots = Paragraph::new(
            "No snapshots found in ~/snapshots directory.\nCreate some snapshots first!",
        )
        .style(Style::default().fg(Color::Yellow))
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        );
        f.render_widget(no_snapshots, area);
        return;
    }

    let items: Vec<ListItem> = app
        .snapshots
        .iter()
        .enumerate()
        .map(|(i, snapshot)| {
            let style = if Some(i) == app.snapshot_list_state.selected() {
                Style::default().fg(Color::Black).bg(Color::Cyan)
            } else {
                Style::default().fg(Color::White)
            };

            let content = format!("📸 {} → {}", snapshot.vm_name, snapshot.snapshot_name);
            ListItem::new(content).style(style)
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        )
        .highlight_style(Style::default().fg(Color::Black).bg(Color::Cyan));

    f.render_stateful_widget(list, area, &mut app.snapshot_list_state.clone());
}

fn render_vm_list(f: &mut Frame, app: &App, area: Rect, title: &str, _show_action: bool) {
    if app.vms.is_empty() {
        let no_vms = Paragraph::new("No VMs found in ~/VMs directory.\nCreate some VMs first!")
            .style(Style::default().fg(Color::Yellow))
            .alignment(Alignment::Center)
            .block(
                Block::default()
                    .title(title)
                    .borders(Borders::ALL)
                    .style(Style::default().fg(Color::White)),
            );
        f.render_widget(no_vms, area);
        return;
    }

    let items: Vec<ListItem> = app
        .vms
        .iter()
        .enumerate()
        .map(|(i, vm)| {
            let style = if Some(i) == app.vm_list_state.selected() {
                Style::default().fg(Color::Black).bg(Color::Cyan)
            } else {
                Style::default().fg(Color::White)
            };

            let status_icon = if vm.is_running { "🟢" } else { "🔴" };
            let status_text = if vm.is_running { "Running" } else { "Stopped" };

            let content = format!("{} {} ({})", status_icon, vm.name, status_text);
            ListItem::new(content).style(style)
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        )
        .highlight_style(Style::default().fg(Color::Black).bg(Color::Cyan));

    f.render_stateful_widget(list, area, &mut app.vm_list_state.clone());
}

fn render_input_form(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);

    // Left side - Field list
    let fields = app.get_fields();
    let items: Vec<ListItem> = fields
        .iter()
        .enumerate()
        .map(|(i, (_, label, value))| {
            let style = if Some(i) == app.field_list_state.selected() {
                Style::default().fg(Color::Black).bg(Color::Cyan)
            } else {
                Style::default().fg(Color::White)
            };

            let content = if value.is_empty() {
                format!("{}: <empty>", label)
            } else {
                format!("{}: {}", label, value)
            };

            ListItem::new(content).style(style)
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title("Configuration")
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        )
        .highlight_style(Style::default().fg(Color::Black).bg(Color::Cyan));

    f.render_stateful_widget(list, chunks[0], &mut app.field_list_state.clone());

    // Right side - Input field
    let selected_field = &fields[app.field_list_state.selected().unwrap_or(0)];
    let input_title = format!("Enter {}", selected_field.1);

    let input = Paragraph::new(app.current_input.as_str())
        .style(Style::default().fg(Color::Yellow))
        .block(
            Block::default()
                .title(input_title)
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::White)),
        );
    f.render_widget(input, chunks[1]);

    // Validation status
    let validation_area = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(3)])
        .split(chunks[1]);

    let is_valid = app.validate_config();
    let validation_text = if is_valid {
        "✅ Configuration is valid - Press F5 to create VM"
    } else {
        "❌ Please fill all required fields"
    };

    let validation_color = if is_valid { Color::Green } else { Color::Red };

    let validation = Paragraph::new(validation_text)
        .style(Style::default().fg(validation_color))
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::ALL));
    f.render_widget(validation, validation_area[1]);
}

fn render_confirm_dialog(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title("Confirm VM Creation")
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Yellow));

    let text = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("VM Name: ", Style::default().fg(Color::Cyan)),
            Span::raw(&app.config.vm_name),
        ]),
        Line::from(vec![
            Span::styled("ISO Path: ", Style::default().fg(Color::Cyan)),
            Span::raw(&app.config.iso_path),
        ]),
        Line::from(vec![
            Span::styled("CPU Threads: ", Style::default().fg(Color::Cyan)),
            Span::raw(&app.config.cpu_threads),
        ]),
        Line::from(vec![
            Span::styled("RAM (MB): ", Style::default().fg(Color::Cyan)),
            Span::raw(&app.config.ram_amount),
        ]),
        Line::from(vec![
            Span::styled("QCOW2 Path: ", Style::default().fg(Color::Cyan)),
            Span::raw(&app.config.qcow_path),
        ]),
        Line::from(vec![
            Span::styled("Display Mode: ", Style::default().fg(Color::Cyan)),
            Span::raw(if app.config.use_gui {
                "GUI"
            } else {
                "Headless"
            }),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Create this VM? (Y/N)",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
    ];

    let paragraph = Paragraph::new(text)
        .block(block)
        .alignment(Alignment::Left)
        .wrap(Wrap { trim: true });

    f.render_widget(paragraph, area);
}

fn render_confirm_delete_dialog(f: &mut Frame, app: &App, area: Rect) {
    let vm_name = if let Some(vm_index) = app.selected_vm_for_action {
        if let Some(vm) = app.vms.get(vm_index) {
            &vm.name
        } else {
            "Unknown"
        }
    } else {
        "Unknown"
    };

    let block = Block::default()
        .title("⚠️  Confirm VM Deletion")
        .borders(Borders::ALL)
        .style(Style::default().fg(Color::Red));

    let text = vec![
        Line::from(""),
        Line::from(Span::styled(
            "WARNING: This action cannot be undone!",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("VM to delete: ", Style::default().fg(Color::White)),
            Span::styled(
                vm_name,
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from("This will permanently delete:"),
        Line::from("• The VM disk image (.qcow2 file)"),
        Line::from("• All associated snapshots"),
        Line::from("• All VM data and configurations"),
        Line::from(""),
        Line::from(Span::styled(
            "Are you sure you want to delete this VM? (Y/N)",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
    ];

    let paragraph = Paragraph::new(text)
        .block(block)
        .alignment(Alignment::Left)
        .wrap(Wrap { trim: true });

    f.render_widget(paragraph, area);
}

fn render_progress(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    let gauge = Gauge::default()
        .block(Block::default().title("Creating VM").borders(Borders::ALL))
        .gauge_style(Style::default().fg(Color::Cyan))
        .percent(app.progress)
        .label(format!("{}%", app.progress));

    f.render_widget(gauge, chunks[0]);

    let status_text = if app.progress < 50 {
        "Creating QCOW2 disk image..."
    } else if app.progress < 100 {
        "Launching QEMU..."
    } else {
        "VM Created!"
    };

    let status = Paragraph::new(status_text)
        .style(Style::default().fg(Color::Green))
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::ALL));

    f.render_widget(status, chunks[1]);
}

fn render_success(f: &mut Frame, _app: &App, area: Rect) {
    let text = vec![
        Line::from(""),
        Line::from(Span::styled(
            "✅ Operation Completed Successfully!",
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("The operation has been completed successfully."),
        Line::from(""),
        Line::from(Span::styled(
            "Press Enter to return to main menu",
            Style::default().fg(Color::Yellow),
        )),
    ];

    let paragraph = Paragraph::new(text)
        .block(
            Block::default()
                .title("Success")
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::Green)),
        )
        .alignment(Alignment::Center);

    f.render_widget(paragraph, area);
}

fn render_error(f: &mut Frame, _app: &App, area: Rect, error_msg: &str) {
    let text = vec![
        Line::from(""),
        Line::from(Span::styled(
            "❌ Error",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(error_msg),
        Line::from(""),
        Line::from(Span::styled(
            "Press Enter to return to main menu or R to retry",
            Style::default().fg(Color::Yellow),
        )),
    ];

    let paragraph = Paragraph::new(text)
        .block(
            Block::default()
                .title("Error")
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::Red)),
        )
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });

    f.render_widget(paragraph, area);
}

fn render_headless_running(f: &mut Frame, _app: &App, area: Rect, vm_name: &str) {
    let text = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!("Headless VM '{}' is running with VNC", vm_name),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("Connect via TigerVNC for setup/installation:"),
        Line::from(""),
        Line::from(Span::styled(
            "vncviewer localhost:5901",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("Or use any VNC client connecting to: localhost:5901"),
        Line::from(""),
        Line::from("After configuring SSH in the VM, you can also use:"),
        Line::from(Span::styled(
            "ssh -p 2222 user@localhost",
            Style::default().fg(Color::Cyan),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "Press Esc to return to main menu",
            Style::default().fg(Color::Gray),
        )),
    ];

    let paragraph = Paragraph::new(text)
        .block(
            Block::default()
                .title("Headless VM with VNC Access")
                .borders(Borders::ALL)
                .style(Style::default().fg(Color::Green)),
        )
        .alignment(Alignment::Center);

    f.render_widget(paragraph, area);
}
