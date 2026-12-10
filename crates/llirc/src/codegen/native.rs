//! Native compiler invocation, linking and phase timing.
use super::toolchain::{has_fast_linker_gold, has_fast_linker_lld, has_tcc};
use super::{
    create_unique_temp_file, runtime_cache, Capabilities, CodegenError, CompileTimings, Compiler,
    OptLevel, TempFileGuard,
};
use llir_syntax::{ast::Program, parser::SpanNode};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::Instant,
};

impl Compiler {
    pub fn compile_to_binary(program: &Program, out_path: &Path) -> Result<(), CodegenError> {
        Self::compile_to_binary_opts(program, out_path, OptLevel::Release, false)
    }

    pub fn compile_to_binary_with_opt(
        program: &Program,
        out_path: &Path,
        opt: OptLevel,
    ) -> Result<(), CodegenError> {
        Self::compile_to_binary_opts(program, out_path, opt, false)
    }

    pub fn compile_to_binary_opts(
        program: &Program,
        out_path: &Path,
        opt: OptLevel,
        gui_subsystem: bool,
    ) -> Result<(), CodegenError> {
        Self::compile_to_binary_spanned(program, None, out_path, opt, gui_subsystem)
    }

    pub fn compile_to_binary_spanned(
        program: &Program,
        spans: Option<&[SpanNode]>,
        out_path: &Path,
        opt: OptLevel,
        gui_subsystem: bool,
    ) -> Result<(), CodegenError> {
        Self::compile_to_binary_with_caps(
            program,
            spans,
            out_path,
            opt,
            gui_subsystem,
            Capabilities::all(),
        )
    }

    pub fn compile_to_binary_with_caps(
        program: &Program,
        spans: Option<&[SpanNode]>,
        out_path: &Path,
        opt: OptLevel,
        gui_subsystem: bool,
        caps: Capabilities,
    ) -> Result<(), CodegenError> {
        Self::compile_to_binary_with_caps_impl(
            program,
            spans,
            out_path,
            opt,
            gui_subsystem,
            caps,
            false,
        )
        .map(|_| ())
    }

    pub fn compile_to_binary_with_caps_timed(
        program: &Program,
        spans: Option<&[SpanNode]>,
        out_path: &Path,
        opt: OptLevel,
        gui_subsystem: bool,
        caps: Capabilities,
    ) -> Result<CompileTimings, CodegenError> {
        Self::compile_to_binary_with_caps_impl(
            program,
            spans,
            out_path,
            opt,
            gui_subsystem,
            caps,
            true,
        )
    }

    fn compile_to_binary_with_caps_impl(
        program: &Program,
        spans: Option<&[SpanNode]>,
        out_path: &Path,
        opt: OptLevel,
        gui_subsystem: bool,
        caps: Capabilities,
        measure: bool,
    ) -> Result<CompileTimings, CodegenError> {
        let mut timings = CompileTimings::default();
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let codegen_started = measure.then(Instant::now);
        let c_src = if measure {
            let (source, phases) = Self::emit_thin_c_with_caps_timed(program, spans, caps)?;
            timings.analysis_ns = phases.analysis_ns;
            timings.codegen_setup_ns = phases.codegen_setup_ns;
            timings.type_inference_ns = phases.type_inference_ns;
            timings.symbol_analysis_ns = phases.symbol_analysis_ns;
            timings.lower_emit_ns = phases.lower_emit_ns;
            timings.generated_c_bytes = phases.generated_c_bytes;
            source
        } else {
            Self::emit_thin_c_with_caps(program, spans, caps)?
        };
        if let Some(started) = codegen_started {
            timings.codegen_ns = started.elapsed().as_nanos();
        }
        if !measure {
            timings.generated_c_bytes = c_src.len();
        }
        let use_tcc = opt == OptLevel::FastCompile
            && (std::env::var("LLIR_FAST_TCC").ok().as_deref() == Some("1")
                || std::env::var("LLIR_CC").ok().as_deref() == Some("tcc"))
            && has_tcc();
        let compiler_cmd = if use_tcc {
            "tcc"
        } else if cfg!(windows) {
            "clang"
        } else {
            "gcc"
        };
        let linker_cmd = if use_tcc {
            "tcc"
        } else if cfg!(windows) && has_fast_linker_lld() {
            "lld"
        } else if !cfg!(windows) && has_fast_linker_gold() {
            "gold"
        } else {
            "system-default"
        };
        let cache_started = measure.then(Instant::now);
        let (rt_libs, runtime_cache_hit) =
            runtime_cache::ensure_cached_runtime_libs(if cfg!(windows) { "clang" } else { "gcc" })?;
        if let Some(started) = cache_started {
            timings.runtime_cache_ns = started.elapsed().as_nanos();
            timings.runtime_cache_hit = Some(runtime_cache_hit);
        }

        let mut cmd = Command::new(compiler_cmd);
        if !use_tcc {
            cmd.arg("-std=c11")
                .arg("-ffunction-sections")
                .arg("-fdata-sections")
                .arg("-s")
                .arg("-Wl,--gc-sections");

            match opt {
                OptLevel::FastCompile => {
                    cmd.arg("-O0").arg("-fno-asynchronous-unwind-tables");
                    if !cfg!(windows) {
                        cmd.arg("-pipe");
                    }
                }
                OptLevel::Release => {
                    cmd.arg("-O2");
                }
            }

            if matches!(linker_cmd, "lld" | "gold") {
                cmd.arg(format!("-fuse-ld={linker_cmd}"));
            }
        }

        let _temp_guard: Option<TempFileGuard>;
        let use_stdin = !use_tcc;
        if use_stdin {
            _temp_guard = None;
            cmd.arg("-x")
                .arg("c")
                .arg("-")
                .arg("-x")
                .arg("none")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        } else {
            let (temp_c, guard) = create_unique_temp_file("c")?;
            fs::write(&temp_c, &c_src)?;
            _temp_guard = Some(guard);
            cmd.arg(&temp_c);
        }

        cmd.args(&rt_libs);
        cmd.arg("-o").arg(out_path);

        if cfg!(windows) {
            if gui_subsystem {
                cmd.arg("-Wl,--subsystem,windows");
            }
            cmd.arg("-lws2_32").arg("-luser32").arg("-lgdi32");
        } else {
            cmd.arg("-lpthread").arg("-ldl");
        }

        let compile_started = measure.then(Instant::now);
        let output = if use_stdin {
            let mut child = cmd.spawn()?;
            // Drain diagnostics while feeding C so a full stderr pipe cannot stall the compiler.
            let mut pipe = child.stdin.take().expect("compiler stdin was piped");
            std::thread::scope(|scope| -> std::io::Result<_> {
                let writer = scope.spawn(move || pipe.write_all(c_src.as_bytes()));
                let output = child.wait_with_output()?;
                let sent = writer.join().expect("compiler input writer panicked");
                if output.status.success() {
                    sent?;
                }
                Ok(output)
            })?
        } else {
            cmd.output()?
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CodegenError::CompileError(stderr.to_string()));
        }

        if let Some(started) = compile_started {
            timings.native_compile_link_ns = started.elapsed().as_nanos();
            timings.native_compiler = Some(compiler_cmd);
            timings.native_linker = Some(linker_cmd);
        }
        Ok(timings)
    }
}
