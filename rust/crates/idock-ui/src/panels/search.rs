use super::*;

const TABS: [&str; 5] = ["全部", "应用", "桌面", "文件", "设置"];

fn category(entry: &CatalogEntry) -> usize {
    if entry.id.starts_with("desk-") {
        2
    } else if entry.id.starts_with("fld-") {
        3
    } else if entry.id.starts_with("settings-") {
        4
    } else {
        1
    }
}

fn bounds(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

impl BarPanelState {
    pub fn search_matches(&self) -> Vec<usize> {
        let q = self.search.text.trim().to_lowercase();
        let terms: Vec<_> = q.split_whitespace().collect();
        let mut found = Vec::new();
        for (idx, entry) in self.catalog_items.iter().enumerate() {
            if self.search_tab != 0 && self.search_tab != category(entry) {
                continue;
            }
            if q.is_empty() {
                found.push((0, idx));
                continue;
            }
            let name = entry.label.to_lowercase();
            let rank = if name == q {
                0
            } else if name.starts_with(&q) {
                1
            } else if terms.iter().all(|term| name.contains(term))
                || (terms.len() == 1 && super::matches_name(&name, &q))
            {
                2
            } else {
                continue;
            };
            found.push((rank, idx));
        }
        if !q.is_empty() {
            found.sort_unstable();
        }
        found.into_iter().map(|(_, idx)| idx).collect()
    }
    fn commands(&self)->Vec<commands::Candidate>{
        commands::candidates(&self.search.text,self.search_tab,self.timer_block)
    }
    pub(crate) fn selected_result(&self)->Option<BarHit>{
        let cmds=self.commands();
        if let Some(c)=cmds.get(self.search_selected){return Some(BarHit::Command(c.action));}
        self.search_matches().get(self.search_selected-cmds.len()).copied().map(BarHit::CatalogItem)
    }
    pub(crate) fn valid_command(&self,action:SearchAction)->bool{
        self.commands().iter().any(|c|c.action==action)
    }
    pub(crate) fn calculated_value(&self)->Option<String>{
        commands::answer(&self.search.text)
    }
    fn search_rows(&self) -> usize {
        ((self.height - 155.) / 46.).floor().max(1.) as usize
    }
    pub fn move_result(&mut self, delta: isize) {
        let count = self.commands().len()+self.search_matches().len();
        self.search_selected = self
            .search_selected
            .saturating_add_signed(delta)
            .min(count.saturating_sub(1));
        self.start_scroll = self.start_scroll.clamp(
            (self.search_selected + 1).saturating_sub(self.search_rows()),
            self.search_selected,
        );
    }
    pub(super) fn render_search(
        &mut self,
        dev: &GraphicsDevice,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
    ) -> Result<()> {
        let x = 32.;
        let width = self.width - 2. * x;
        let field = bounds(x, 26., width - 40., 46.);
        self.search_rect = field;
        self.hits.push((BarHit::SearchBox, field));
        widgets::draw_search_input(dev, rt, field, &self.search, pal, self.search.caret_visible)?;
        if !self.search.text.is_empty() {
            self.push_btn(
                dev,
                rt,
                BarHit::ClearSearch,
                bounds(field.right - 31., 35., 26., 28.),
                "\u{e711}",
                11.,
                FontWeight::Normal,
                FontFace::Symbol,
                pal,
                None,
            )?;
        }
        self.push_btn(
            dev,
            rt,
            BarHit::Dismiss,
            bounds(x + width - 32., 33., 32., 32.),
            "\u{e711}",
            14.,
            FontWeight::Normal,
            FontFace::Symbol,
            pal,
            None,
        )?;
        let results = self.search_matches();
        let commands=self.commands();
        let count = commands.len()+results.len();
        let tab_w = ((width - 76.) / 5.).clamp(38., 62.);
        for (index, title) in TABS.iter().enumerate() {
            let active = self.search_tab == index;
            self.push_btn(
                dev,
                rt,
                BarHit::SearchTab(index),
                bounds(x + tab_w * index as f32, 83., tab_w - 4., 28.),
                title,
                13.,
                if active {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Normal
                },
                FontFace::Ui,
                pal,
                active.then_some(pal.selection),
            )?;
        }
        let mut muted = pal.ink;
        muted.a = 178;
        let count_text = if self.catalog_loading {
            "正在加载".into()
        } else {
            format!("{count} 项")
        };
        draw_text_aligned(
            dev,
            rt,
            &count_text,
            bounds(x + width - 76., 83., 70., 28.),
            12.,
            FontWeight::Normal,
            muted,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
        )?;
        let rows = self.search_rows();
        self.start_scroll = self.start_scroll.min(count.saturating_sub(rows));
        self.search_selected = self.search_selected.min(count.saturating_sub(1));
        if count == 0 {
            let message = if self.catalog_loading {
                "正在读取本地项目…"
            } else {
                "没有匹配的结果"
            };
            draw_text_aligned(
                dev,
                rt,
                message,
                bounds(x, 122. + rows as f32 * 23. - 16., width, 32.),
                15.,
                FontWeight::Medium,
                muted,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
        }
        for (slot, idx) in (0..count)
            .skip(self.start_scroll)
            .take(rows)
            .enumerate()
        {
            let selected = self.start_scroll + slot == self.search_selected;
            let hit=if let Some(cmd)=commands.get(idx){BarHit::Command(cmd.action)}else{BarHit::CatalogItem(results[idx-commands.len()])};
            let y = 121. + slot as f32 * 46.;
            self.push_btn(
                dev,
                rt,
                hit,
                bounds(x, y, width, 44.),
                "",
                14.,
                FontWeight::Medium,
                FontFace::Ui,
                pal,
                selected.then_some(pal.selection),
            )?;
            let lift = self.hover_motion.amount(hit);
            let icon = bounds(x + 10. - lift, y + 8. - lift, 28. + lift * 2., 28. + lift * 2.);
            let (label,kind)=if let Some(cmd)=commands.get(idx){
                vector_art::draw_idock_mark(rt,icon,pal.ink)?;
                (cmd.label.as_str(),cmd.kind)
            } else {
                let entry=&self.catalog_items[results[idx-commands.len()]];
            if entry.is_folder {
                vector_art::draw_files_art(&dev.d2d_factory, rt, icon)?;
            } else if let Some(Some(bitmap)) = self.catalog_icons.get(&entry.icon_path) {
                draw_icon_bitmap(rt, icon, bitmap)?;
            } else if category(entry) == 4 {
                let fmt = dev.text_format(
                    FontFace::Symbol,
                    21.,
                    FontWeight::Normal,
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                )?;
                unsafe {
                    let brush = rt.CreateSolidColorBrush(&d2d_color(pal.ink), None)?;
                    rt.DrawText(
                        &[0xe713],
                        &fmt,
                        &icon,
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            } else {
                vector_art::draw_default_art(dev, rt, icon, &entry.label)?;
            }
            let kind = match category(entry) {
                3 if entry.target_path.contains("\\Downloads\\") => "下载",
                3 => "文档",
                4 => "系统设置",
                k => TABS[k],
            };
            (entry.label.as_str(),kind)
            };
            draw_text_aligned(
                dev,
                rt,
                label,
                bounds(x + 51., y, width - 148., 44.),
                14.,
                if selected {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Normal
                },
                pal.ink,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            draw_text_aligned(
                dev,
                rt,
                kind,
                bounds(x + width - 96., y, 80., 44.),
                12.,
                FontWeight::Normal,
                muted,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;
        }
        let bottom = self.height - 52.;
        draw_text_aligned(
            dev,
            rt,
            "iDock 搜索",
            bounds(x + 6., bottom, 100., 26.),
            12.,
            FontWeight::Medium,
            muted,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        )?;
        draw_text_aligned(
            dev,
            rt,
            "↑ ↓ 选择     Enter 打开     Esc 关闭",
            bounds(x + 100., bottom, width - 106., 26.),
            12.,
            FontWeight::Normal,
            muted,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
        )?;
        Ok(())
    }
}

#[test]
fn local_results_rank_and_select() {
    let mut panel = BarPanelState::default();
    for (id, label) in [
        ("desk-1", "我的笔记"),
        ("prog-1", "笔记本"),
        ("fld-1", "笔记"),
        ("prog-2", "Notepad"),
    ] {
        panel.catalog_items.push(CatalogEntry {
            id: id.into(),
            label: label.into(),
            icon_path: String::new(),
            target_path: String::new(),
            is_folder: false,
            arguments: None,
        });
    }
    panel.search.insert_str("笔记");
    assert_eq!(panel.search_matches(), vec![2, 1, 0]);
    panel.move_result(1);
    assert_eq!(panel.search_matches()[panel.search_selected], 1);
    panel.search_tab = 1;
    assert_eq!(panel.search_matches(), vec![1]);
    panel.search.clear();
    panel.search.insert_str("NOTE");
    assert_eq!(panel.search_matches(), vec![3]);
}
