/// Built-in colorscheme definitions for `lokote themes`.
pub struct BuiltinTheme {
    pub name: &'static str,
    pub conf: &'static str,
}

pub const BUILTIN_THEMES: &[BuiltinTheme] = &[
    BuiltinTheme {
        name: "default",
        conf: r#"foreground            #dddddd
background            #000000
cursor                #cccccc
cursor_text_color     #111111
selection_foreground  #000000
selection_background  #fffacd
url_color             #0087bd
scrollbar_color       #666666
scrollbar_hover_color #aaaaaa
color0  #000000
color8  #767676
color1  #cc0403
color9  #f2201f
color2  #19cb00
color10 #23fd00
color3  #cecb00
color11 #fffd00
color4  #0d73cc
color12 #1a8fff
color5  #cb1ed1
color13 #fd28ff
color6  #0dcdcd
color14 #14ffff
color7  #dddddd
color15 #ffffff"#,
    },
    BuiltinTheme {
        name: "catppuccin-mocha",
        conf: r#"foreground            #cdd6f4
background            #1e1e2e
cursor                #f5e0dc
cursor_text_color     #1e1e2e
selection_foreground  #1e1e2e
selection_background  #f5e0dc
url_color             #f5e0dc
scrollbar_color       #585b70
scrollbar_hover_color #89b4fa
color0  #45475a
color8  #585b70
color1  #f38ba8
color9  #f38ba8
color2  #a6e3a1
color10 #a6e3a1
color3  #f9e2af
color11 #f9e2af
color4  #89b4fa
color12 #89b4fa
color5  #f5c2e7
color13 #f5c2e7
color6  #94e2d5
color14 #94e2d5
color7  #bac2de
color15 #a6adc8"#,
    },
    BuiltinTheme {
        name: "catppuccin-latte",
        conf: r#"foreground            #4c4f69
background            #eff1f5
cursor                #dc8a78
cursor_text_color     #eff1f5
selection_foreground  #eff1f5
selection_background  #dc8a78
url_color             #dc8a78
scrollbar_color       #acb0be
scrollbar_hover_color #1e66f5
color0  #5c5f77
color8  #6c6f85
color1  #d20f39
color9  #d20f39
color2  #40a02b
color10 #40a02b
color3  #df8e1d
color11 #df8e1d
color4  #1e66f5
color12 #1e66f5
color5  #ea76cb
color13 #ea76cb
color6  #179299
color14 #179299
color7  #acb0be
color15 #bcc0cc"#,
    },
    BuiltinTheme {
        name: "dracula",
        conf: r#"foreground            #f8f8f2
background            #282a36
cursor                #f8f8f2
cursor_text_color     #282a36
selection_foreground  #f8f8f2
selection_background  #44475a
url_color             #8be9fd
scrollbar_color       #44475a
scrollbar_hover_color #bd93f9
color0  #21222c
color8  #6272a4
color1  #ff5555
color9  #ff6e6e
color2  #50fa7b
color10 #69ff94
color3  #f1fa8c
color11 #ffffa5
color4  #bd93f9
color12 #d6acff
color5  #ff79c6
color13 #ff92df
color6  #8be9fd
color14 #a4ffff
color7  #f8f8f2
color15 #ffffff"#,
    },
    BuiltinTheme {
        name: "nord",
        conf: r#"foreground            #d8dee9
background            #2e3440
cursor                #d8dee9
cursor_text_color     #2e3440
selection_foreground  #2e3440
selection_background  #88c0d0
url_color             #88c0d0
scrollbar_color       #4c566a
scrollbar_hover_color #88c0d0
color0  #3b4252
color8  #4c566a
color1  #bf616a
color9  #bf616a
color2  #a3be8c
color10 #a3be8c
color3  #ebcb8b
color11 #ebcb8b
color4  #81a1c1
color12 #81a1c1
color5  #b48ead
color13 #b48ead
color6  #88c0d0
color14 #8fbcbb
color7  #e5e9f0
color15 #eceff4"#,
    },
    BuiltinTheme {
        name: "tokyo-night",
        conf: r#"foreground            #c0caf5
background            #1a1b26
cursor                #c0caf5
cursor_text_color     #1a1b26
selection_foreground  #c0caf5
selection_background  #33467c
url_color             #73daca
scrollbar_color       #414868
scrollbar_hover_color #7aa2f7
color0  #15161e
color8  #414868
color1  #f7768e
color9  #f7768e
color2  #9ece6a
color10 #9ece6a
color3  #e0af68
color11 #e0af68
color4  #7aa2f7
color12 #7aa2f7
color5  #bb9af7
color13 #bb9af7
color6  #7dcfff
color14 #7dcfff
color7  #a9b1d6
color15 #c0caf5"#,
    },
    BuiltinTheme {
        name: "gruvbox-dark",
        conf: r#"foreground            #ebdbb2
background            #282828
cursor                #ebdbb2
cursor_text_color     #282828
selection_foreground  #ebdbb2
selection_background  #504945
url_color             #83a598
scrollbar_color       #504945
scrollbar_hover_color #fabd2f
color0  #282828
color8  #928374
color1  #cc241d
color9  #fb4934
color2  #98971a
color10 #b8bb26
color3  #d79921
color11 #fabd2f
color4  #458588
color12 #83a598
color5  #b16286
color13 #d3869b
color6  #689d6a
color14 #8ec07c
color7  #a89984
color15 #ebdbb2"#,
    },
    BuiltinTheme {
        name: "one-dark",
        conf: r#"foreground            #abb2bf
background            #282c34
cursor                #528bff
cursor_text_color     #282c34
selection_foreground  #abb2bf
selection_background  #3e4451
url_color             #61afef
scrollbar_color       #4b5263
scrollbar_hover_color #61afef
color0  #282c34
color8  #5c6370
color1  #e06c75
color9  #e06c75
color2  #98c379
color10 #98c379
color3  #e5c07b
color11 #e5c07b
color4  #61afef
color12 #61afef
color5  #c678dd
color13 #c678dd
color6  #56b6c2
color14 #56b6c2
color7  #abb2bf
color15 #ffffff"#,
    },
    BuiltinTheme {
        name: "solarized-dark",
        conf: r#"foreground            #839496
background            #002b36
cursor                #93a1a1
cursor_text_color     #002b36
selection_foreground  #002b36
selection_background  #93a1a1
url_color             #268bd2
scrollbar_color       #073642
scrollbar_hover_color #268bd2
color0  #073642
color8  #002b36
color1  #dc322f
color9  #cb4b16
color2  #859900
color10 #586e75
color3  #b58900
color11 #657b83
color4  #268bd2
color12 #839496
color5  #d33682
color13 #6c71c4
color6  #2aa198
color14 #93a1a1
color7  #eee8d5
color15 #fdf6e3"#,
    },
    BuiltinTheme {
        name: "rose-pine",
        conf: r#"foreground            #e0def4
background            #191724
cursor                #524f67
cursor_text_color     #e0def4
selection_foreground  #e0def4
selection_background  #403d52
url_color             #9ccfd8
scrollbar_color       #403d52
scrollbar_hover_color #ebbcba
color0  #26233a
color8  #6e6a86
color1  #eb6f92
color9  #eb6f92
color2  #31748f
color10 #31748f
color3  #f6c177
color11 #f6c177
color4  #9ccfd8
color12 #9ccfd8
color5  #c4a7e7
color13 #c4a7e7
color6  #ebbcba
color14 #ebbcba
color7  #e0def4
color15 #e0def4"#,
    },
];

pub fn find_builtin(name: &str) -> Option<&'static BuiltinTheme> {
    BUILTIN_THEMES
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
}
