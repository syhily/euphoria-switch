use std::path::Path;

pub fn generate(include: &Path) -> bindgen::Bindings {
    crate::base()
        .header_contents(
            "yu_asoundlib.h",
            "#define __ASOUNDLIB_H\n\
             #include <unistd.h>\n\
             #include <stdio.h>\n\
             #include <stdlib.h>\n\
             #include <sys/types.h>\n\
             #include <string.h>\n\
             #include <fcntl.h>\n\
             #include <poll.h>\n\
             #include <errno.h>\n\
             #include <stdarg.h>\n\
             #include <stdint.h>\n\
             #include <time.h>\n\
             #include \"global.h\"\n\
             #include \"input.h\"\n\
             #include \"output.h\"\n\
             #include \"error.h\"\n\
             #include \"conf.h\"\n\
             #include \"control.h\"\n\
             #include \"pcm.h\"\n",
        )
        .clang_arg(format!("-I{}", include.display()))
        .allowlist_function("snd_pcm_(open|close|set_params|writei|recover|drop|prepare)")
        .allowlist_type("^(snd_pcm_(t|uframes_t|sframes_t)|_snd_pcm_(format|access|stream))$")
        .rustified_enum("^_snd_pcm_(format|access|stream)$")
        .wrap_unsafe_ops(true)
        .dynamic_library_name("Alsa")
        .dynamic_link_require_all(true)
        .generate()
        .expect("alsa bindings")
}
