use crate::daten::Wolke;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};
use std::sync::Arc;
use wgpu::util::DeviceExt;
use wgpu::*;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Bild {
    pub kamera: [[f32; 4]; 4],
    pub pixel: [f32; 4],
    pub gebiet: [f32; 4],
    pub licht: [f32; 4],
    pub lod: [f32; 4],
    pub optionen: [u32; 4],
}
pub struct Auftrag {
    pub bild: Bild,
    pub wolke: Arc<Wolke>,
    pub neu: bool,
    pub sonnen: Vec<[f32; 5]>,
}
struct Speicher {
    wolke: Arc<Wolke>,
    bloecke: Vec<Block>,
}
struct Block {
    id: usize,
    hoehen: [f32; 2],
    textur: Texture,
    punkte: Buffer,
    fein: bool,
    anzahl: u32,
    liste: Buffer,
    befehl: Buffer,
    auslesen: BindGroup,
    zeichnen: BindGroup,
    stunden: Buffer,
    werfen: BindGroup,
    messen: BindGroup,
}
impl Block {
    fn sichtbar_bis(&self, bild: &Bild) -> u32 {
        if self.fein || bild.lod[0] == 0. {
            return self.anzahl;
        }
        let [links, unten] = crate::daten::ecke(self.id);
        let [ost, nord, hoch, offset] = bild.kamera.map(|spalte| spalte[3]);
        let naechste = offset
            + ost * links
            + nord * unten
            + 100. * (ost.min(0.) + nord.min(0.))
            + hoch * self.hoehen[usize::from(hoch < 0.)];
        if naechste <= 0.005 {
            return self.anzahl;
        }
        let ende = (bild.lod[0] / naechste.powi(2)).ceil() as u32;
        self.anzahl.min(ende.saturating_add(1))
    }
}
type Sicht = ([[f32; 4]; 4], [f32; 3], [f32; 4], u32, u32);
pub struct Grafik {
    parameter: Buffer,
    grenzen: Buffer,
    skala_neu: bool,
    pub repaint: Option<eframe::egui::Context>,
    tiefen: Buffer,
    werfen: ComputePipeline,
    horizont: ComputePipeline,
    raster: BindGroup,
    messen: ComputePipeline,
    zeichnen: RenderPipeline,
    auslesen: ComputePipeline,
    sicht: Option<Sicht>,
    speicher: Option<Speicher>,
}
fn puffer(geraet: &Device, size: u64, usage: BufferUsages) -> Buffer {
    geraet.create_buffer(&BufferDescriptor {
        label: None,
        size,
        usage: usage | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
fn gruppe(geraet: &Device, layout: &BindGroupLayout, puffer: &[&Buffer]) -> BindGroup {
    let eintraege: Vec<_> = puffer
        .iter()
        .enumerate()
        .map(|(index, wert)| BindGroupEntry {
            binding: index as u32,
            resource: wert.as_entire_binding(),
        })
        .collect();
    geraet.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout,
        entries: &eintraege,
    })
}
pub fn schattengebiet(wolke: &Wolke) -> [f32; 4] {
    let schritt = 0.4;
    let breite = if wolke.fein == 0 {
        0.
    } else {
        2. * (wolke.breite / schritt / 2.).ceil()
    };
    [wolke.mitte[0], wolke.mitte[1], schritt, breite]
}

fn rastergruppe(
    geraet: &Device,
    horizont: &ComputePipeline,
    parameter: &Buffer,
    tiefen: &Buffer,
) -> BindGroup {
    geraet.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout: &horizont.get_bind_group_layout(0),
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: parameter.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 2,
                resource: tiefen.as_entire_binding(),
            },
        ],
    })
}

impl Grafik {
    pub fn skala(
        &mut self,
        geraet: &Device,
        queue: &Queue,
    ) -> Option<std::sync::mpsc::Receiver<Option<[f32; 2]>>> {
        if !self.skala_neu {
            return None;
        }
        self.skala_neu = false;
        let lesen = puffer(geraet, 8, BufferUsages::MAP_READ);
        let mut encoder = geraet.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.grenzen, 0, &lesen, 0, 8);
        queue.submit([encoder.finish()]);
        let (sender, empfang) = std::sync::mpsc::channel();
        let daten = lesen.clone();
        lesen.slice(..).map_async(MapMode::Read, move |erfolg| {
            if erfolg.is_ok() {
                let werte = daten.slice(..).get_mapped_range();
                let &[tief, hoch] = bytemuck::from_bytes::<[u32; 2]>(&werte);
                let bereich = (hoch != 0).then(|| {
                    let unten = 4194304. - tief as f32;
                    let oben = hoch as f32 - 4194304.;
                    let mitte = (unten + oben) * 0.5;
                    let halb = (oben - unten).max(1000.) * 0.5;
                    [(mitte - halb) / 1000., (mitte + halb) / 1000.]
                });
                let _ = sender.send(bereich);
            }
        });
        Some(empfang)
    }
    pub fn mittelwert(
        &self,
        geraet: &Device,
        queue: &Queue,
        wolke: &Arc<Wolke>,
        punkte: &[(usize, usize)],
        ctx: eframe::egui::Context,
    ) -> Option<std::sync::mpsc::Receiver<[f32; 2]>> {
        let speicher = self.speicher.as_ref()?;
        if punkte.is_empty() || wolke.fein == 0 || !Arc::ptr_eq(wolke, &speicher.wolke) {
            return None;
        }
        let anzahl = punkte.len();
        let lesen = puffer(geraet, anzahl as u64 * 8, BufferUsages::MAP_READ);
        let mut encoder = geraet.create_command_encoder(&Default::default());
        for (ziel, &(block, index)) in punkte.iter().enumerate() {
            encoder.copy_buffer_to_buffer(
                &speicher.bloecke[block].stunden,
                index as u64 * 8,
                &lesen,
                ziel as u64 * 8,
                8,
            );
        }
        queue.submit([encoder.finish()]);
        let (sender, empfang) = std::sync::mpsc::channel();
        let puffer = lesen.clone();
        lesen.slice(..).map_async(MapMode::Read, move |erfolg| {
            if erfolg.is_ok() {
                let daten = puffer.slice(..).get_mapped_range();
                let mut summen = [0.; 2];
                for wert in bytemuck::cast_slice::<u8, [f32; 2]>(&daten) {
                    summen[0] += wert[0];
                    summen[1] += wert[1];
                }
                let _ = sender.send(summen.map(|summe| summe / anzahl as f32));
            }
            ctx.request_repaint();
        });
        Some(empfang)
    }
    pub fn neu(geraet: &Device, format: TextureFormat) -> Self {
        let modul = geraet.create_shader_module(include_wgsl!("wolke.wgsl"));
        let parameter = puffer(
            geraet,
            std::mem::size_of::<Bild>() as u64,
            BufferUsages::UNIFORM,
        );
        let tiefen = puffer(geraet, 2048 * 2048 * 4, BufferUsages::STORAGE);
        let rechner = |name| {
            geraet.create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(name),
                layout: None,
                module: &modul,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let werfen = rechner("werfen");
        let auslesen = rechner("auslesen");
        let messen = rechner("messen");
        let horizont = rechner("horizont");
        let raster = rastergruppe(geraet, &horizont, &parameter, &tiefen);
        let zeichnen = geraet.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Punktwolke"),
            layout: None,
            vertex: VertexState {
                module: &modul,
                entry_point: Some("zeichnen"),
                compilation_options: Default::default(),
                buffers: &[VertexBufferLayout {
                    array_stride: 4,
                    step_mode: VertexStepMode::Instance,
                    attributes: &vertex_attr_array![0=>Uint32],
                }],
            },
            fragment: Some(FragmentState {
                module: &modul,
                entry_point: Some("farbe"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        Self {
            parameter,
            grenzen: puffer(geraet, 8, BufferUsages::STORAGE | BufferUsages::COPY_SRC),
            skala_neu: false,
            repaint: None,
            tiefen,
            werfen,
            horizont,
            raster,
            messen,
            zeichnen,
            auslesen,
            sicht: None,
            speicher: None,
        }
    }
}
impl CallbackTrait for Auftrag {
    fn prepare(
        &self,
        geraet: &Device,
        queue: &Queue,
        _bildschirm: &ScreenDescriptor,
        encoder: &mut CommandEncoder,
        res: &mut CallbackResources,
    ) -> Vec<CommandBuffer> {
        let gpu = res.get_mut::<Grafik>().unwrap();
        let seite = self.bild.gebiet[3] as u64;
        if !self.sonnen.is_empty() && seite * seite * 4 > gpu.tiefen.size() {
            let platz = seite.next_multiple_of(128);
            gpu.tiefen = puffer(geraet, platz * platz * 4, BufferUsages::STORAGE);
            gpu.raster = rastergruppe(geraet, &gpu.horizont, &gpu.parameter, &gpu.tiefen);
            if let Some(speicher) = &mut gpu.speicher {
                for block in &mut speicher.bloecke {
                    let binden = [&gpu.parameter, &block.punkte, &gpu.tiefen, &block.stunden];
                    block.werfen =
                        gruppe(geraet, &gpu.werfen.get_bind_group_layout(0), &binden[..3]);
                    block.messen = gruppe(geraet, &gpu.messen.get_bind_group_layout(0), &binden);
                }
            }
        }
        let mut neu_geladen = Vec::new();
        if gpu
            .speicher
            .as_ref()
            .is_none_or(|speicher| !Arc::ptr_eq(&speicher.wolke, &self.wolke))
        {
            if self.bild.lod[0] == 0. || self.bild.optionen[1] < 4 {
                gpu.sicht = None;
            }
            let mut vorhanden = std::collections::HashMap::new();
            if let Some(alt) = gpu.speicher.take() {
                for block in alt.bloecke {
                    vorhanden.insert(block.id, block);
                }
            }
            let mut bloecke = Vec::new();
            for (index, kachel) in self.wolke.kacheln.iter().enumerate() {
                let fein = kachel.fein;
                let teil = kachel.punkte.as_slice();
                let alt = vorhanden.remove(&kachel.id);
                let seite = kachel
                    .luftbild
                    .as_ref()
                    .map_or(1, |bild| (bild.len() / 4).isqrt() as u32);
                let textur = match alt.as_ref() {
                    Some(block) if block.textur.width() == seite => block.textur.clone(),
                    _ => geraet.create_texture_with_data(
                        queue,
                        &TextureDescriptor {
                            label: Some("DOP20"),
                            size: Extent3d {
                                width: seite,
                                height: seite,
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: TextureDimension::D2,
                            format: TextureFormat::Rgba8Unorm,
                            usage: TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        },
                        util::TextureDataOrder::LayerMajor,
                        kachel
                            .luftbild
                            .as_ref()
                            .map(|bild| bild.as_slice())
                            .unwrap_or(&[0; 4]),
                    ),
                };
                if let Some(mut block) =
                    alt.filter(|block| block.fein == fein && block.anzahl == teil.len() as u32)
                {
                    if block.textur.width() != seite {
                        block.zeichnen =
                            gpu.zeichengruppe(geraet, &block.punkte, &block.stunden, &textur);
                        block.textur = textur;
                    }
                    bloecke.push(block);
                    continue;
                }
                neu_geladen.push(index);
                let punkte = geraet.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("Messpunkte"),
                    contents: bytemuck::cast_slice(teil),
                    usage: BufferUsages::VERTEX | BufferUsages::STORAGE,
                });
                let stunden = puffer(
                    geraet,
                    if fein { teil.len() as u64 * 8 } else { 8 },
                    BufferUsages::VERTEX | BufferUsages::STORAGE | BufferUsages::COPY_SRC,
                );
                let binden = [&gpu.parameter, &punkte, &gpu.tiefen, &stunden];
                let werfen = gruppe(geraet, &gpu.werfen.get_bind_group_layout(0), &binden[..3]);
                let messen = gruppe(geraet, &gpu.messen.get_bind_group_layout(0), &binden);
                let liste = puffer(
                    geraet,
                    teil.len() as u64 * 4,
                    BufferUsages::STORAGE | BufferUsages::VERTEX,
                );
                let befehl = geraet.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("Zeichenbefehl"),
                    contents: bytemuck::cast_slice(&[4u32, 0, if fein { 0 } else { 4 }, 0]),
                    usage: BufferUsages::STORAGE
                        | BufferUsages::INDIRECT
                        | BufferUsages::COPY_DST
                        | BufferUsages::COPY_SRC,
                });
                let auslesen = geraet.create_bind_group(&BindGroupDescriptor {
                    label: None,
                    layout: &gpu.auslesen.get_bind_group_layout(0),
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: gpu.parameter.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: punkte.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 4,
                            resource: liste.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 5,
                            resource: befehl.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 8,
                            resource: gpu.grenzen.as_entire_binding(),
                        },
                    ],
                });
                let zeichnen = gpu.zeichengruppe(geraet, &punkte, &stunden, &textur);
                bloecke.push(Block {
                    id: kachel.id,
                    hoehen: teil
                        .iter()
                        .fold([f32::INFINITY, f32::NEG_INFINITY], |[min, max], punkt| {
                            [
                                min.min(punkt[2]).min(punkt[3]),
                                max.max(punkt[2]).max(punkt[3]),
                            ]
                        })
                        .map(|wert| (wert as i32 >> 5) as f32 * 0.001),
                    textur,
                    punkte,
                    fein,
                    anzahl: teil.len() as u32,
                    liste,
                    befehl,
                    auslesen,
                    zeichnen,
                    stunden,
                    werfen,
                    messen,
                });
            }
            if !vorhanden.is_empty() {
                gpu.sicht = None;
            }
            gpu.speicher = Some(Speicher {
                wolke: self.wolke.clone(),
                bloecke,
            });
        }
        let speicher = gpu.speicher.as_ref().unwrap();
        if self.neu {
            for block in speicher.bloecke.iter().filter(|block| block.fein) {
                encoder.clear_buffer(&block.stunden, 0, None)
            }
        }
        let sicht = (
            self.bild.kamera,
            [self.bild.pixel[0], self.bild.pixel[1], self.bild.pixel[2]],
            self.bild.lod,
            self.bild.optionen[0],
            self.bild.optionen[3],
        );
        let alles = gpu.sicht != Some(sicht);
        if alles || !neu_geladen.is_empty() {
            gpu.sicht = Some(sicht);
            if alles {
                encoder.clear_buffer(&gpu.grenzen, 0, None);
                neu_geladen.clear();
                neu_geladen.extend(0..speicher.bloecke.len());
            }
            gpu.skala_neu = true;
            if self.bild.optionen[1] < 4 || self.bild.optionen[3] != u32::MAX {
                if let Some(ctx) = &gpu.repaint {
                    ctx.request_repaint();
                }
            }
            queue.write_buffer(&gpu.parameter, 0, bytemuck::bytes_of(&self.bild));
            for &index in &neu_geladen {
                encoder.clear_buffer(&speicher.bloecke[index].befehl, 4, Some(4));
            }
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(&gpu.auslesen);
            for index in neu_geladen {
                let block = &speicher.bloecke[index];
                pass.set_bind_group(0, &block.auslesen, &[]);
                pass.dispatch_workgroups(block.sichtbar_bis(&self.bild).div_ceil(256), 1, 1);
            }
        } else if self.sonnen.is_empty() {
            queue.write_buffer(&gpu.parameter, 0, bytemuck::bytes_of(&self.bild));
        }
        if self.sonnen.is_empty() || self.wolke.fein == 0 {
            return vec![];
        }
        let bilder: Vec<_> = self
            .sonnen
            .iter()
            .map(|&[ost, nord, steigung, dauer, energie]| {
                let mut bild = self.bild;
                bild.licht = [ost, nord, steigung, dauer];
                bild.optionen[2] = energie.to_bits();
                bild
            })
            .collect();
        let vorlage = geraet.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&bilder),
            usage: BufferUsages::COPY_SRC,
        });
        let laenge = std::mem::size_of::<Bild>() as u64;
        for index in 0..bilder.len() {
            encoder.copy_buffer_to_buffer(
                &vorlage,
                index as u64 * laenge,
                &gpu.parameter,
                0,
                laenge,
            );
            let breite = self.bild.gebiet[3] as u32;
            encoder.clear_buffer(&gpu.tiefen, 0, Some(u64::from(breite * breite) * 4));
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(&gpu.werfen);
            for block in speicher.bloecke.iter().filter(|block| block.fein) {
                pass.set_bind_group(0, &block.werfen, &[]);
                pass.dispatch_workgroups(block.anzahl.div_ceil(256), 1, 1);
            }
            pass.set_pipeline(&gpu.horizont);
            pass.set_bind_group(0, &gpu.raster, &[]);
            pass.dispatch_workgroups(breite.div_ceil(64), 1, 1);
            pass.set_pipeline(&gpu.messen);
            for block in speicher.bloecke.iter().filter(|block| block.fein) {
                pass.set_bind_group(0, &block.messen, &[]);
                pass.dispatch_workgroups(block.anzahl.div_ceil(256), 1, 1);
            }
        }
        vec![]
    }
    fn paint(
        &self,
        _info: eframe::egui::PaintCallbackInfo,
        pass: &mut RenderPass<'static>,
        res: &CallbackResources,
    ) {
        res.get::<Grafik>().unwrap().zeichnen(pass);
    }
}

impl Grafik {
    fn zeichengruppe(
        &self,
        geraet: &Device,
        punkte: &Buffer,
        stunden: &Buffer,
        textur: &Texture,
    ) -> BindGroup {
        let ansicht = textur.create_view(&Default::default());
        geraet.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &self.zeichnen.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.parameter.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: punkte.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: stunden.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 7,
                    resource: BindingResource::TextureView(&ansicht),
                },
                BindGroupEntry {
                    binding: 9,
                    resource: self.grenzen.as_entire_binding(),
                },
            ],
        })
    }

    fn zeichnen(&self, pass: &mut RenderPass<'_>) {
        let speicher = self.speicher.as_ref().unwrap();
        pass.set_pipeline(&self.zeichnen);
        for block in &speicher.bloecke {
            pass.set_bind_group(0, &block.zeichnen, &[]);
            pass.set_vertex_buffer(0, block.liste.slice(..));
            pass.draw_indirect(&block.befehl, 0);
        }
    }
}

#[test]
fn farben_und_modi_gpu() {
    use crate::Farbe;
    let instanz = Instance::default();
    let adapter = pollster::block_on(instanz.request_adapter(&Default::default())).unwrap();
    let (geraet, queue) =
        pollster::block_on(adapter.request_device(&Default::default(), None)).unwrap();
    let mut res = CallbackResources::default();
    res.insert(Grafik::neu(&geraet, TextureFormat::Rgba8Unorm));
    let textur = |format, usage| {
        geraet.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | usage,
            view_formats: &[],
        })
    };
    let ziel = textur(TextureFormat::Rgba8Unorm, TextureUsages::COPY_SRC);
    let ansicht = ziel.create_view(&Default::default());
    let tiefe = textur(TextureFormat::Depth32Float, TextureUsages::empty())
        .create_view(&Default::default());
    let wolke = crate::daten::zusammenstellen(
        vec![crate::daten::Kachel {
            id: 0,
            fein: true,
            punkte: Arc::new(vec![[0., 0., 2., 2.]]),
            luftbild: Some(Arc::new([20, 80, 160, 255].repeat(4))),
        }],
        String::new(),
    );
    let lesen = puffer(&geraet, 48, BufferUsages::MAP_READ);
    for (reihe, (modus, energie)) in [(0, true), (1, true), (2, false), (2, true)]
        .into_iter()
        .enumerate()
    {
        for (spalte, farbe) in [Farbe::Farbig, Farbe::Hoehe, Farbe::Sonne]
            .into_iter()
            .enumerate()
        {
            let mut bild = <Bild as bytemuck::Zeroable>::zeroed();
            bild.kamera = glam::Mat4::IDENTITY.to_cols_array_2d();
            bild.pixel = [1., 1., 1., 1.];
            bild.optionen = [0, farbe.shader(modus, energie), 0, u32::MAX];
            let auftrag = Auftrag {
                bild,
                wolke: wolke.clone(),
                neu: false,
                sonnen: vec![],
            };
            let mut encoder = geraet.create_command_encoder(&Default::default());
            auftrag.prepare(
                &geraet,
                &queue,
                &ScreenDescriptor {
                    size_in_pixels: [1, 1],
                    pixels_per_point: 1.,
                },
                &mut encoder,
                &mut res,
            );
            let gpu = res.get::<Grafik>().unwrap();
            if reihe == 0 && spalte == 0 {
                queue.write_buffer(
                    &gpu.speicher.as_ref().unwrap().bloecke[0].stunden,
                    0,
                    bytemuck::cast_slice(&[0.25f32, 0.75]),
                );
            }
            gpu.zeichnen(&mut encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &ansicht,
                    resolve_target: None,
                    ops: Operations::default(),
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &tiefe,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            }));
            encoder.copy_texture_to_buffer(
                ziel.as_image_copy(),
                TexelCopyBufferInfo {
                    buffer: &lesen,
                    layout: TexelCopyBufferLayout {
                        offset: ((reihe * 3 + spalte) * 4) as u64,
                        ..Default::default()
                    },
                },
                Extent3d::default(),
            );
            queue.submit([encoder.finish()]);
        }
    }
    lesen
        .slice(..)
        .map_async(MapMode::Read, |wert| wert.unwrap());
    let _ = geraet.poll(Maintain::Wait);
    let daten = lesen.slice(..).get_mapped_range();
    let pixel = bytemuck::cast_slice::<u8, [u8; 4]>(&daten);
    assert_eq!(pixel[0], [20, 80, 160, 255]);
    assert_eq!(pixel[2], pixel[5]);
    assert!(pixel[8][2] > pixel[8][0] && pixel[11][0] > pixel[11][2]);
    for zeile in pixel.chunks_exact(3) {
        assert!(zeile.iter().all(|wert| wert[3] == 255));
        assert_ne!(zeile[0], zeile[1]);
        assert_ne!(zeile[0], zeile[2]);
        assert_ne!(zeile[1], zeile[2]);
    }
}

#[test]
#[ignore = "Lädt 100 lokale Kacheln und benötigt eine Compute-GPU"]
fn hundert_kacheln() {
    use crate::daten::{starten, Ausschnitt};
    let pfad = std::path::PathBuf::from("../haus/geodaten/lasermap");
    let index = std::fs::read_to_string(pfad.join("kacheln/index.js")).unwrap();
    let zahlen: Vec<usize> = index
        .split_once('[')
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0
        .split(',')
        .map(|wert| wert.trim().parse().unwrap())
        .collect();
    let auswahl = Ausschnitt::default().mit_analyse([0., 0.], 600., 100, 700.);
    assert_eq!(auswahl.ids.len(), 100);
    let erwartet: usize = auswahl.ids.iter().map(|&id| zahlen[id]).sum();
    let lader = starten(pfad, Default::default());
    lader.ziel.send(auswahl).unwrap();
    let wolke = lader.ausgabe.recv().unwrap().unwrap();
    assert_eq!(wolke.fein, erwartet);
    let instanz = Instance::default();
    let adapter =
        pollster::block_on(instanz.request_adapter(&RequestAdapterOptions::default())).unwrap();
    let (geraet, queue) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default(), None)).unwrap();
    let mut res = CallbackResources::default();
    res.insert(Grafik::neu(&geraet, TextureFormat::Bgra8Unorm));
    let mut bild = <Bild as bytemuck::Zeroable>::zeroed();
    bild.gebiet = schattengebiet(&wolke);
    bild.optionen = [0, 1, wolke.fein as u32, u32::MAX];
    let auftrag = Auftrag {
        bild,
        wolke,
        neu: true,
        sonnen: vec![[1., 0., 1., 1., 0.5]],
    };
    let mut encoder = geraet.create_command_encoder(&Default::default());
    auftrag.prepare(
        &geraet,
        &queue,
        &ScreenDescriptor {
            size_in_pixels: [1, 1],
            pixels_per_point: 1.,
        },
        &mut encoder,
        &mut res,
    );
    queue.submit([encoder.finish()]);
    let _ = geraet.poll(Maintain::Wait);
    println!("100 Kacheln: {erwartet} Detailpunkte");
}

#[test]
#[ignore = "Vergleicht die Besonnung realer Dachpunkte mit 16 und 100 Kacheln"]
fn dachvergleich() {
    use crate::daten::{starten, Ausschnitt};
    let lader = starten("../haus/geodaten/lasermap".into(), Default::default());
    let instanz = Instance::default();
    let adapter =
        pollster::block_on(instanz.request_adapter(&RequestAdapterOptions::default())).unwrap();
    let (geraet, queue) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default(), None)).unwrap();
    let mut res = CallbackResources::default();
    res.insert(Grafik::neu(&geraet, TextureFormat::Bgra8Unorm));
    let mut referenz = Vec::new();
    for limit in [16, 100] {
        lader
            .ziel
            .send(Ausschnitt::default().mit_analyse([0., 0.], 600., limit, 700.))
            .unwrap();
        let wolke = lader.ausgabe.recv().unwrap().unwrap();
        let mut bild = <Bild as bytemuck::Zeroable>::zeroed();
        bild.gebiet = schattengebiet(&wolke);
        let schritt = bild.gebiet[2];
        bild.optionen = [1, 2, 0, u32::MAX];
        let auftrag = Auftrag {
            bild,
            wolke,
            neu: true,
            sonnen: [110., 150., 190., 230., 260.]
                .map(|az| crate::sonne::richtung(az, 55., 1., 0.5))
                .to_vec(),
        };
        let mut encoder = geraet.create_command_encoder(&Default::default());
        auftrag.prepare(
            &geraet,
            &queue,
            &ScreenDescriptor {
                size_in_pixels: [1, 1],
                pixels_per_point: 1.,
            },
            &mut encoder,
            &mut res,
        );
        let speicher = res.get::<Grafik>().unwrap().speicher.as_ref().unwrap();
        let mut werte = Vec::new();
        for (block, teil) in speicher.bloecke.iter().zip(&auftrag.wolke.kacheln) {
            if !teil.fein {
                continue;
            }
            for (index, wert) in teil.punkte.iter().enumerate() {
                if wert[0].abs() < 32.
                    && wert[1].abs() < 32.
                    && (wert[3] as i32 & 31) == 6
                    && wert[3] > 32000. * 3.
                {
                    werte.push((&block.stunden, index));
                }
            }
        }
        assert!(werte.len() > 1000);
        let lesen = puffer(&geraet, werte.len() as u64 * 8, BufferUsages::MAP_READ);
        for (ziel, (quelle, index)) in werte.iter().enumerate() {
            encoder.copy_buffer_to_buffer(quelle, *index as u64 * 8, &lesen, ziel as u64 * 8, 8);
        }
        queue.submit([encoder.finish()]);
        lesen.slice(..).map_async(MapMode::Read, |ok| ok.unwrap());
        let _ = geraet.poll(Maintain::Wait);
        let messung =
            bytemuck::cast_slice::<u8, [f32; 2]>(&lesen.slice(..).get_mapped_range()).to_vec();
        println!(
            "{limit} Kacheln: {schritt:.3} m Raster, {} Dachpunkte, {:.2} % besonnt",
            messung.len(),
            messung.iter().map(|wert| wert[0]).sum::<f32>() * 20. / messung.len() as f32
        );
        if limit == 16 {
            referenz = messung;
        } else {
            assert_eq!(referenz.len(), messung.len());
            let anders = referenz
                .iter()
                .zip(messung.iter())
                .filter(|(vorher, nachher)| vorher != nachher)
                .count();
            assert_eq!(anders, 0);
        }
    }
}

#[test]
fn schatten_gpu() {
    let instanz = Instance::default();
    let adapter =
        pollster::block_on(instanz.request_adapter(&RequestAdapterOptions::default())).unwrap();
    let (geraet, queue) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default(), None)).unwrap();
    let mut res = CallbackResources::default();
    res.insert(Grafik::neu(&geraet, TextureFormat::Bgra8Unorm));
    let wolke = Arc::new(Wolke {
        kacheln: vec![
            [0., 0., 320006., 2.],
            [-5., 0., 2., 2.],
            [5., 0., 2., 2.],
            [-15., 0., 2., 2.],
            [0., 5., 320014., 320014.],
            [-5., 5., 2., 2.],
        ]
        .into_iter()
        .enumerate()
        .map(|(id, punkt)| crate::daten::Kachel {
            luftbild: None,
            id,
            fein: true,
            punkte: Arc::new(vec![punkt]),
        })
        .collect(),
        fein: 6,
        mitte: [0., 0.],
        breite: 40.,
        meldung: String::new(),
    });
    let lesen = puffer(&geraet, 72, BufferUsages::MAP_READ);
    for variante in [0, 1] {
        let auftrag = Auftrag {
            wolke: wolke.clone(),
            neu: true,
            sonnen: vec![[1., 0., 1., 0.5, 0.125], [1., 0., 1., 0.75, 0.375]],
            bild: Bild {
                kamera: glam::Mat4::from_translation(glam::Vec3::new(5., 0., 0.))
                    .to_cols_array_2d(),
                pixel: [0.; 4],
                gebiet: [0., 0., 0.4, 128.],
                licht: [0.; 4],
                lod: [0.; 4],
                optionen: [variante, 2, 6, u32::MAX],
            },
        };
        let mut encoder = geraet.create_command_encoder(&Default::default());
        auftrag.prepare(
            &geraet,
            &queue,
            &ScreenDescriptor {
                size_in_pixels: [1, 1],
                pixels_per_point: 1.,
            },
            &mut encoder,
            &mut res,
        );
        let mut ziel = 0;
        for block in &res
            .get::<Grafik>()
            .unwrap()
            .speicher
            .as_ref()
            .unwrap()
            .bloecke
        {
            let laenge = u64::from(block.anzahl) * 8;
            encoder.copy_buffer_to_buffer(&block.stunden, 0, &lesen, ziel, laenge);
            encoder.copy_buffer_to_buffer(&block.befehl, 4, &lesen, 48 + ziel / 2, 4);
            ziel += laenge;
        }
        queue.submit([encoder.finish()]);
        lesen
            .slice(..)
            .map_async(MapMode::Read, |ergebnis| ergebnis.unwrap());
        let _ = geraet.poll(Maintain::Wait);
        assert_eq!(
            bytemuck::cast_slice::<u8, [f32; 2]>(&lesen.slice(..48).get_mapped_range()),
            &[
                [1.25, 0.5],
                if variante == 0 { [0., 0.] } else { [1.25, 0.5] },
                [1.25, 0.5],
                [1.25, 0.5],
                [1.25, 0.5],
                [1.25, 0.5]
            ]
        );
        assert_eq!(
            bytemuck::cast_slice::<u8, u32>(&lesen.slice(48..).get_mapped_range()),
            &[0, 1, 0, 0, 0, 0]
        );
        lesen.unmap();
        let skala = res
            .get_mut::<Grafik>()
            .unwrap()
            .skala(&geraet, &queue)
            .unwrap();
        let _ = geraet.poll(Maintain::Wait);
        assert_eq!(skala.try_recv().unwrap(), Some([-0.5, 0.5]));
        let mut rand = wolke.kacheln.clone();
        rand[0].luftbild = Some(Arc::new([20, 80, 160, 255].repeat(4)));
        rand.push(crate::daten::Kachel {
            luftbild: None,
            id: 8,
            fein: false,
            punkte: Arc::new(vec![[10., 10., 2., 2.]]),
        });
        let wechsel = Auftrag {
            bild: Bild {
                optionen: [variante, 3, 0, u32::MAX],
                ..auftrag.bild
            },
            sonnen: vec![],
            neu: false,
            wolke: Arc::new(Wolke {
                kacheln: rand,
                fein: 6,
                mitte: wolke.mitte,
                breite: wolke.breite,
                meldung: String::new(),
            }),
        };
        let mut encoder = geraet.create_command_encoder(&Default::default());
        wechsel.prepare(
            &geraet,
            &queue,
            &ScreenDescriptor {
                size_in_pixels: [1, 1],
                pixels_per_point: 1.,
            },
            &mut encoder,
            &mut res,
        );
        let vorhanden = &res
            .get::<Grafik>()
            .unwrap()
            .speicher
            .as_ref()
            .unwrap()
            .bloecke;
        encoder.copy_buffer_to_buffer(&vorhanden[0].stunden, 0, &lesen, 0, 4);
        queue.submit([encoder.finish()]);
        let messung = res
            .get::<Grafik>()
            .unwrap()
            .mittelwert(
                &geraet,
                &queue,
                &wechsel.wolke,
                &[(0, 0), (1, 0)],
                Default::default(),
            )
            .unwrap();
        lesen
            .slice(..)
            .map_async(MapMode::Read, |wert| wert.unwrap());
        let _ = geraet.poll(Maintain::Wait);
        assert_eq!(
            bytemuck::cast_slice::<u8, f32>(&lesen.slice(..).get_mapped_range())[0],
            1.25
        );
        assert_eq!(
            messung.try_recv().unwrap(),
            if variante == 0 {
                [0.625, 0.25]
            } else {
                [1.25, 0.5]
            }
        );
        lesen.unmap();
    }
    let karte = crate::daten::zusammenstellen(
        vec![crate::daten::Kachel {
            id: 42,
            fein: false,
            luftbild: None,
            punkte: Arc::new(vec![[0., 0., 2., 2.]; 512]),
        }],
        String::new(),
    );
    for (tiefe, budget, erwartet) in [
        (1., 137., 137u32),
        (2., 137., 35),
        (1., 138., 138),
        (1., 1000., 512),
    ] {
        let mut bild = <Bild as bytemuck::Zeroable>::zeroed();
        bild.kamera = (glam::Mat4::IDENTITY * tiefe).to_cols_array_2d();
        bild.lod[0] = budget;
        bild.optionen[3] = u32::MAX;
        let auftrag = Auftrag {
            bild,
            wolke: karte.clone(),
            neu: false,
            sonnen: vec![],
        };
        let mut encoder = geraet.create_command_encoder(&Default::default());
        auftrag.prepare(
            &geraet,
            &queue,
            &ScreenDescriptor {
                size_in_pixels: [1, 1],
                pixels_per_point: 1.,
            },
            &mut encoder,
            &mut res,
        );
        let block = &res
            .get::<Grafik>()
            .unwrap()
            .speicher
            .as_ref()
            .unwrap()
            .bloecke[0];
        encoder.copy_buffer_to_buffer(&block.befehl, 4, &lesen, 0, 4);
        queue.submit([encoder.finish()]);
        lesen
            .slice(..)
            .map_async(MapMode::Read, |wert| wert.unwrap());
        let _ = geraet.poll(Maintain::Wait);
        assert_eq!(
            bytemuck::cast_slice::<u8, u32>(&lesen.slice(..).get_mapped_range())[0],
            erwartet
        );
        lesen.unmap();
    }
}
