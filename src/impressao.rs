//! A tela de impressão do Windows 11, a mesma que o Fotos usa, com as três opções que ele acrescenta: tamanho da
//! foto, margens e ajuste. O app entrega a página desenhada, e assim todo formato que abre também imprime.
//!
//! Nos blocos `unsafe`, as estruturas passadas são locais e vivem durante as chamadas, e os objetos COM ficam presos
//! enquanto são usados. O que foge disto está explicado no lugar.

use nucleo::decod::{self, Imagem, Orientacao, wic};
use nucleo::papel::{self, Escolhas, Quadro};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use windows::Foundation::{IReference, TypedEventHandler};
use windows::Graphics::Printing::OptionDetails::PrintTaskOptionDetails;
use windows::Graphics::Printing::{
    IPrintDocumentSource, IPrintDocumentSource_Impl, PrintManager, PrintOrientation, PrintPageDescription, PrintTask,
    PrintTaskCompletion, PrintTaskOptions, PrintTaskRequest, PrintTaskSourceRequestedHandler, StandardPrintTaskOptions,
};
use windows::Win32::Foundation::{E_FAIL, E_POINTER, HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::Win32::Graphics::Printing::{FinalPageCount, IPrintPreviewDxgiPackageTarget};
use windows::Win32::Storage::Xps::Printing::IPrintDocumentPackageTarget;
use windows::Win32::System::WinRT::Printing::{
    IPrintDocumentPageSource, IPrintDocumentPageSource_Impl, IPrintManagerInterop, IPrintPreviewPageCollection,
    IPrintPreviewPageCollection_Impl,
};
use windows::core::{Error, HSTRING, IInspectable, Interface, Ref, Result, factory, h, implement};
use windows_core::IUnknownImpl;
use windows_numerics::Matrix3x2;

/// Pontos por polegada da foto no papel; acima disto o olho não vê diferença, e a memória quadruplica.
const NITIDEZ: f32 = 300.0;
/// Lado maior da foto na prévia.
const PREVIA: u32 = 1600;

pub struct Pedido {
    pub foto: PathBuf,
    /// Como a foto está na tela, com os giros que o arquivo não guarda.
    pub orientacao: Orientacao,
    pub falhou: Box<dyn Fn() + Send + Sync>,
}

/// A foto reduzida e o tamanho verdadeiro dela, em pé.
type Lida = (Imagem, (u32, u32));

/// A foto de uma impressão e o que foi escolhido para ela.
struct Trabalho {
    pedido: Pedido,
    previa: OnceLock<std::result::Result<Lida, String>>,
    folha: Mutex<Option<(PrintPageDescription, Escolhas)>>,
    alvo: Mutex<Option<Alvo>>,
}

/// Onde a prévia é desenhada.
struct Alvo(IPrintPreviewDxgiPackageTarget);
// SAFETY: o Windows entrega este objeto para ser chamado de qualquer thread, e ele fica atrás de um Mutex.
unsafe impl Send for Alvo {}

type Espera = Arc<Mutex<Option<Arc<Trabalho>>>>;

thread_local! {
    /// O Windows aceita um só ouvinte por janela.
    static OUVINTE: RefCell<Option<(PrintManager, Espera)>> = const { RefCell::new(None) };
}

fn abrir_cadeado<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Mostra a tela de impressão. Precisa ser chamada na thread da janela.
pub fn imprimir(janela: isize, pedido: Pedido) -> Result<()> {
    let janela = HWND(janela as *mut c_void);
    let interop = factory::<PrintManager, IPrintManagerInterop>()?;
    let trabalho = Arc::new(Trabalho {
        pedido,
        previa: OnceLock::new(),
        folha: Mutex::new(None),
        alvo: Mutex::new(None),
    });
    OUVINTE.with_borrow_mut(|o| -> Result<()> {
        let (_, espera) = match o {
            Some(o) => o,
            None => {
                let gerente: PrintManager = unsafe { interop.GetForWindow(janela)? };
                let espera = Espera::default();
                let e = Arc::clone(&espera);
                gerente.PrintTaskRequested(&TypedEventHandler::new(
                    move |_, a: Ref<windows::Graphics::Printing::PrintTaskRequestedEventArgs>| match abrir_cadeado(&e)
                        .take()
                    {
                        Some(t) => preparar(&a.ok()?.Request()?, &t),
                        None => Ok(()),
                    },
                ))?;
                o.insert((gerente, espera))
            }
        };
        abrir_cadeado(espera).replace(Arc::clone(&trabalho));
        Ok(())
    })?;
    // Lê a foto enquanto a janela abre.
    std::thread::spawn(move || _ = trabalho.previa());
    let _: windows_future::IAsyncOperation<bool> = unsafe { interop.ShowPrintUIForWindowAsync(janela)? };
    Ok(())
}

fn preparar(pedido: &PrintTaskRequest, t: &Arc<Trabalho>) -> Result<()> {
    let nome = t.pedido.foto.file_name().unwrap_or_default();
    let fonte = Arc::clone(t);
    let tarefa: PrintTask = pedido.CreatePrintTask(
        &HSTRING::from(nome),
        &PrintTaskSourceRequestedHandler::new(move |a| {
            let f: IPrintDocumentSource = Fonte(Arc::clone(&fonte)).into();
            a.ok()?.SetSource(&f)
        }),
    )?;
    let opcoes = tarefa.Options()?;
    // Como o Fotos, que sempre começa com a folha deitada.
    _ = opcoes.SetOrientation(PrintOrientation::Landscape);
    let detalhes = PrintTaskOptionDetails::GetFromPrintTaskOptions(&opcoes)?;
    let ordem = detalhes.DisplayedOptions()?;
    ordem.Clear()?;
    for o in [
        StandardPrintTaskOptions::Copies()?,
        StandardPrintTaskOptions::Orientation()?,
        StandardPrintTaskOptions::MediaSize()?,
    ] {
        ordem.Append(&o)?;
    }
    let nomes: Vec<_> = papel::TAMANHOS.iter().map(|t| t.0).collect();
    for (id, titulo, itens) in [
        (h!("tamanho"), "Tamanho da foto", &nomes[..]),
        (h!("margens"), "Margens da Página", &["Normal", "Uniforme"]),
        (h!("ajuste"), "Ajustar", &["Preencher a página", "Reduzir para caber"]),
    ] {
        let lista = detalhes.CreateItemListOption(id, &HSTRING::from(titulo))?;
        for (i, nome) in itens.iter().enumerate() {
            lista.AddItem(&HSTRING::from(i.to_string()), &HSTRING::from(*nome))?;
        }
        ordem.Append(id)?;
    }
    let trabalho = Arc::clone(t);
    detalhes.OptionChanged(&TypedEventHandler::new(move |_, _| {
        // As opções do Windows já refazem a prévia; as do app, só a pedido.
        match &*abrir_cadeado(&trabalho.alvo) {
            Some(a) => unsafe { a.0.InvalidatePreview() },
            None => Ok(()),
        }
    }))?;
    let trabalho = Arc::clone(t);
    tarefa.Completed(&TypedEventHandler::new(
        move |_, a: Ref<windows::Graphics::Printing::PrintTaskCompletedEventArgs>| {
            abrir_cadeado(&trabalho.alvo).take();
            if a.ok()?.Completion()? == PrintTaskCompletion::Failed {
                (trabalho.pedido.falhou)();
            }
            Ok(())
        },
    ))?;
    Ok(())
}

impl Trabalho {
    fn ler(&self, lado: u32) -> std::result::Result<Lida, String> {
        wic::iniciar_com();
        let a = decod::abrir(&self.pedido.foto, Some((lado, lado))).map_err(|f| f.to_string())?;
        let o = self.pedido.orientacao;
        Ok((a.imagem.orientar(o), o.tamanho(a.natural)))
    }

    fn previa(&self) -> Result<&Lida> {
        self.previa
            .get_or_init(|| self.ler(PREVIA))
            .as_ref()
            .map_err(|e| Error::new(E_FAIL, e.as_str()))
    }

    /// Guarda a folha e as opções atuais.
    fn escolher(&self, opcoes: &IInspectable) -> Result<()> {
        let opcoes: PrintTaskOptions = opcoes.cast()?;
        let folha = opcoes.GetPageDescription(1)?;
        let mapa = PrintTaskOptionDetails::GetFromPrintTaskOptions(&opcoes)?.Options()?;
        let valor = |id: &HSTRING| -> Option<usize> {
            let v: IReference<HSTRING> = mapa.Lookup(id).ok()?.Value().ok()?.cast().ok()?;
            v.Value().ok()?.to_string_lossy().parse().ok()
        };
        let escolhas = Escolhas {
            tamanho: valor(h!("tamanho")).unwrap_or(0),
            uniforme: valor(h!("margens")) == Some(1),
            inteira: valor(h!("ajuste")) == Some(1),
        };
        abrir_cadeado(&self.folha).replace((folha, escolhas));
        Ok(())
    }

    /// A folha, o quadro e o lugar da foto.
    fn pagina(&self) -> Result<(PrintPageDescription, Quadro, Quadro)> {
        let (folha, escolhas) = abrir_cadeado(&self.folha).ok_or(Error::from(E_POINTER))?;
        let (f, u) = (folha.PageSize, folha.ImageableRect);
        let util = Quadro {
            x: u.X,
            y: u.Y,
            largura: u.Width,
            altura: u.Height,
        };
        let (quadro, lugar) = papel::arrumar((f.Width, f.Height), util, self.previa()?.1, escolhas);
        Ok((folha, quadro, lugar))
    }
}

#[implement(IPrintDocumentSource, IPrintDocumentPageSource, IPrintPreviewPageCollection)]
struct Fonte(Arc<Trabalho>);

impl IPrintDocumentSource_Impl for Fonte_Impl {}

impl IPrintDocumentPageSource_Impl for Fonte_Impl {
    fn GetPreviewPageCollection(&self, alvo: Ref<IPrintDocumentPackageTarget>) -> Result<IPrintPreviewPageCollection> {
        let previa = unsafe { alvo.ok()?.GetPackageTarget(&IPrintPreviewDxgiPackageTarget::IID)? };
        abrir_cadeado(&self.0.alvo).replace(Alvo(previa));
        Ok(self.to_interface())
    }

    fn MakeDocument(&self, opcoes: Ref<IInspectable>, alvo: Ref<IPrintDocumentPackageTarget>) -> Result<()> {
        self.0.escolher(opcoes.ok()?)?;
        let (folha, quadro, lugar) = self.0.pagina()?;
        let nitidez = NITIDEZ.min(folha.DpiX.max(96) as f32) / papel::POLEGADA;
        let lado = (lugar.largura.max(lugar.altura) * nitidez).ceil() as u32;
        let (imagem, _) = self.0.ler(lado).map_err(|e| Error::new(E_FAIL, e))?;
        let (_, placa, contexto) = grafico()?;
        let propriedades = D2D1_PRINT_CONTROL_PROPERTIES {
            fontSubset: D2D1_PRINT_FONT_SUBSET_MODE_DEFAULT,
            rasterDPI: NITIDEZ,
            colorSpace: D2D1_COLOR_SPACE_SRGB,
        };
        let tamanho = D2D_SIZE_F {
            width: folha.PageSize.Width,
            height: folha.PageSize.Height,
        };
        unsafe {
            let controle = placa.CreatePrintControl(&wic::fabrica()?, alvo.ok()?, Some(&propriedades))?;
            let pagina = contexto.CreateCommandList()?;
            contexto.SetTarget(&pagina);
            desenhar(&contexto, &imagem, quadro, lugar, None)?;
            pagina.Close()?;
            controle.AddPage(&pagina, tamanho, None, None, None)?;
            controle.Close()
        }
    }
}

impl IPrintPreviewPageCollection_Impl for Fonte_Impl {
    fn Paginate(&self, _: u32, opcoes: Ref<IInspectable>) -> Result<()> {
        self.0.escolher(opcoes.ok()?)?;
        match &*abrir_cadeado(&self.0.alvo) {
            Some(a) => unsafe { a.0.SetJobPageCount(FinalPageCount, 1) },
            None => Ok(()),
        }
    }

    fn MakePage(&self, _: u32, largura: f32, altura: f32) -> Result<()> {
        let (folha, quadro, lugar) = self.0.pagina()?;
        let (d3d, _, contexto) = grafico()?;
        // O dobro, para continuar nítida em telas com escala e no zoom da prévia.
        let pontos = papel::POLEGADA * 2.0;
        let descricao = D3D11_TEXTURE2D_DESC {
            Width: (largura * 2.0).ceil().max(1.0) as u32,
            Height: (altura * 2.0).ceil().max(1.0) as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let mut textura = None;
        unsafe {
            d3d.CreateTexture2D(&descricao, None, Some(&mut textura))?;
            let superficie: IDXGISurface = textura.ok_or(Error::from(E_POINTER))?.cast()?;
            let mapa = contexto.CreateBitmapFromDxgiSurface(&superficie, None)?;
            contexto.SetTarget(&mapa);
            let escala = 2.0 * largura / folha.PageSize.Width;
            desenhar(&contexto, &self.0.previa()?.0, quadro, lugar, Some(escala))?;
            match &*abrir_cadeado(&self.0.alvo) {
                Some(a) => a.0.DrawPage(1, &superficie, pontos, pontos),
                None => Ok(()),
            }
        }
    }
}

/// Um conjunto novo a cada página: a impressão é rara, e nada fica ocupando memória depois.
fn grafico() -> Result<(ID3D11Device, ID2D1Device, ID2D1DeviceContext)> {
    let mut d3d = None;
    unsafe {
        for tipo in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            let r = D3D11CreateDevice(
                None,
                tipo,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            );
            if r.is_ok() {
                break;
            }
        }
        let d3d: ID3D11Device = d3d.ok_or(Error::from(E_FAIL))?;
        let fabrica: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
        let placa = fabrica.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
        let contexto = placa.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        Ok((d3d, placa, contexto))
    }
}

/// Com `escala`, é a prévia, que precisa do papel pintado de branco.
fn desenhar(c: &ID2D1DeviceContext, i: &Imagem, quadro: Quadro, lugar: Quadro, escala: Option<f32>) -> Result<()> {
    let em = |q: Quadro| D2D_RECT_F {
        left: q.x,
        top: q.y,
        right: q.x + q.largura,
        bottom: q.y + q.altura,
    };
    let formato = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: papel::POLEGADA,
        dpiY: papel::POLEGADA,
        ..Default::default()
    };
    let t = D2D_SIZE_U {
        width: i.largura,
        height: i.altura,
    };
    // SAFETY: `pixels` tem `altura` linhas de `largura * 4` bytes.
    unsafe {
        let mapa = c.CreateBitmap(t, Some(i.pixels.as_ptr().cast()), i.largura * 4, &formato)?;
        c.BeginDraw();
        if let Some(e) = escala {
            c.Clear(Some(&D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            }));
            c.SetTransform(&Matrix3x2::scale(e, e));
        }
        c.PushAxisAlignedClip(&em(quadro), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        c.DrawBitmap(
            &mapa,
            Some(&em(lugar)),
            1.0,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            None,
            None,
        );
        c.PopAxisAlignedClip();
        c.EndDraw(None, None)
    }
}
