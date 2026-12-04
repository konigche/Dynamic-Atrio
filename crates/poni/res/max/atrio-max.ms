-- Dynamic Atrio para 3ds Max (atrio-max.ms), version del script 1.
--
-- Lo instala la isla en la carpeta de scripts de inicio de 3ds Max. Escribe en
-- %LOCALAPPDATA%\DynamicAtrio\max\ lo que 3ds Max renderiza (escena, camara,
-- frames, una miniatura de cada frame) y el tiempo que trabajas en 3ds Max. La
-- isla lee esa carpeta y lo manda a Atrio. Nada sale de la PC sin la isla.
--
-- El tiempo cuenta en pasos de 10 s solo con 3ds Max al frente y si moviste
-- el mouse o tecleaste en esos 10 s; una pausa de hasta un minuto entre
-- pasos tambien cuenta (pensar), una mas larga no. Mientras renderiza no
-- cuenta. Nada de esto toca la escena: solo lee y escribe archivos propios.
--
-- Archivos (JSON en UTF-8, horas en UTC):
--   render-<pid>.json         el render de este 3ds Max
--   thumbs\<job>-<frame>.jpg  miniatura de 480 px de cada frame terminado
--   work-<dia>-<pid>.json     el tiempo del dia por escena

(
  -- Si ya corria (se ejecuto otra vez el script), se apaga el anterior.
  try (if AtrioMaxState != undefined do AtrioMaxState.stop()) catch ()
  global AtrioMaxState = undefined
  global AtrioMaxTick
  global AtrioMaxRedraw

  struct AtrioMaxS (
    version = 1,
    dir = "",
    thumbs = "",
    pid = 0,
    inv = undefined,
    utf8 = undefined,
    clockSw = undefined,
    native = undefined,
    timer = undefined,
    -- El render en curso
    job = undefined,
    rendering = false,
    jState = "",
    jScene = "", jPath = "", jCamera = "", jRenderer = "", jOutput = "",
    jW = 0, jH = 0, jStart = 0, jEnd = 0, jNth = 1, jTotal = 1, jDone = 0,
    jFrame = undefined, jFrameAt = "", jFrameSec = 0, jStarted = "", jEnded = "", jBeat = 0,
    jFrames = #(),
    pending = undefined,
    -- El tiempo de trabajo del dia
    day = "",
    wPaths = #(), wNames = #(), wSecs = #(), wFirst = #(), wLast = #(),
    wDirty = false, wSaved = 0,
    lastTick = 0, lastInput = -1000, grace = 0, lastMouse = undefined, redrawn = false,

    fn secs = ((clockSw.ElapsedMilliseconds / 1000L) as integer),
    fn iso = ((dotNetClass "System.DateTime").UtcNow.ToString "yyyy-MM-dd'T'HH:mm:ss'Z'" inv),
    fn today = ((dotNetClass "System.DateTime").Now.ToString "yyyy-MM-dd" inv),

    fn js s = (
      if s == undefined do s = ""
      s = s as string
      s = substituteString s "\\" "\\\\"
      s = substituteString s "\"" "\\\""
      s = substituteString s "\n" "\\n"
      s = substituteString s "\r" "\\r"
      s = substituteString s "\t" "\\t"
      "\"" + s + "\""
    ),
    fn jsn v = (if v == undefined then "null" else (v as string)),

    -- Escribe a un temporal y lo pone en su lugar: la isla nunca lee un archivo a medias.
    fn writeFile path txt = (
      local tmp = path + ".tmp"
      local F = dotNetClass "System.IO.File"
      try (
        F.WriteAllText tmp txt utf8
        if F.Exists path do F.Delete path
        F.Move tmp path
        true
      ) catch (false)
    ),

    fn rendererName = (
      local r = try ((classOf renderers.current) as string) catch ("")
      case of (
        (matchPattern r pattern:"*Corona*"): "Corona"
        (matchPattern r pattern:"*V_Ray_GPU*"): "V-Ray GPU"
        (matchPattern r pattern:"*V_Ray*"): "V-Ray"
        (matchPattern r pattern:"*Arnold*"): "Arnold"
        (matchPattern r pattern:"*Scanline*"): "Scanline"
        (matchPattern r pattern:"*ART_Renderer*"): "ART"
        (matchPattern r pattern:"*Redshift*"): "Redshift"
        (matchPattern r pattern:"*FStorm*"): "FStorm"
        (matchPattern r pattern:"*Octane*"): "Octane"
        default: substituteString r "_" " "
      )
    ),

    fn cameraName = (
      local c = try (getActiveCamera()) catch (undefined)
      if c != undefined then c.name else (
        local t = try (viewport.getType()) catch (undefined)
        case t of (
          #view_persp_user: "Perspectiva"
          #view_top: "Superior"
          #view_front: "Frontal"
          #view_left: "Izquierda"
          #view_right: "Derecha"
          default: "Vista"
        )
      )
    ),

    -- "1,3,5-12" -> 10 frames
    fn pickupCount str = (
      local n = 0
      for part in (filterString str ",") do (
        local ab = filterString part "-"
        if ab.count == 2 then (
          local a = ab[1] as integer
          local b = ab[2] as integer
          if a != undefined and b != undefined do n += (abs (b - a)) + 1
        ) else n += 1
      )
      if n < 1 then 1 else n
    ),

    fn sceneKey = (if maxFileName == "" then "sin-guardar" else maxFilePath + maxFileName),
    fn sceneLabel = (if maxFileName == "" then "Sin guardar" else maxFileName),

    -- ------------------------------------------------------------------
    -- Render

    fn renderPath = (dir + "render-" + (pid as string) + ".json"),

    fn writeRender = (
      if job == undefined do return false
      local ss = stringStream ""
      format "{\"v\":1,\"sv\":%,\"pid\":%,\"job\":%,\"state\":%," version pid (js job) (js jState) to:ss
      format "\"scene\":%,\"path\":%,\"camera\":%,\"renderer\":%,\"output\":%," (js jScene) (js jPath) (js jCamera) (js jRenderer) (js jOutput) to:ss
      format "\"w\":%,\"h\":%,\"start\":%,\"end\":%,\"nth\":%,\"total\":%,\"done\":%,\"frame\":%," jW jH jStart jEnd jNth jTotal jDone (jsn jFrame) to:ss
      format "\"frameAt\":%,\"started\":%,\"updated\":%,\"ended\":%,\"frames\":[" (js jFrameAt) (js jStarted) (js (iso())) (if jEnded == "" then "null" else js jEnded) to:ss
      for i = 1 to jFrames.count do (
        local f = jFrames[i]
        if i > 1 do format "," to:ss
        format "{\"f\":%,\"s\":%,\"at\":%,\"thumb\":%}" f[1] f[2] (js f[3]) (js f[4]) to:ss
      )
      format "]}" to:ss
      writeFile (renderPath()) (ss as string)
    ),

    fn saveThumb frame = (
      local name = job + "-" + (frame as string) + ".jpg"
      local bm = undefined
      try (bm = getLastRenderedImage copy:false) catch (bm = undefined)
      -- V-Ray con su propio frame buffer
      if (bm == undefined or bm.width < 2) and (matchPattern jRenderer pattern:"V-Ray*") do (
        try (bm = vrayVFBGetChannelBitmap 1) catch (bm = undefined)
      )
      if bm == undefined or bm.width < 2 or bm.height < 2 do return ""
      local w = 480
      local h = ((480.0 * bm.height / bm.width) as integer)
      if h < 1 do h = 1
      if h > 960 do h = 960
      local ok = false
      try (
        try (JPEG.setQuality 82) catch ()
        local t = bitmap w h filename:(thumbs + name)
        copy bm t
        save t
        close t
        ok = true
      ) catch (ok = false)
      if ok then name else ""
    ),

    fn preRender = (
      try (
        rendering = true
        local frames = case rendTimeType of (
          2: #(animationRange.start.frame as integer, animationRange.end.frame as integer)
          3: #(rendStart.frame as integer, rendEnd.frame as integer)
          default: #(currentTime.frame as integer, currentTime.frame as integer)
        )
        jNth = if rendTimeType == 1 then 1 else (if rendNThFrame < 1 then 1 else rendNThFrame)
        jStart = frames[1]
        jEnd = frames[2]
        jTotal = case rendTimeType of (
          1: 1
          4: pickupCount rendPickupFrames
          default: (((abs (jEnd - jStart)) / jNth) + 1)
        )
        jScene = sceneLabel()
        jPath = if maxFileName == "" then "" else maxFilePath + maxFileName
        jCamera = cameraName()
        jRenderer = rendererName()
        jOutput = if rendSaveFile then rendOutputFilename else ""
        jW = renderWidth
        jH = renderHeight
        -- El trabajo aparece en su primer frame (las vistas previas de materiales nunca).
        job = undefined
        jDone = 0
        jFrames = #()
        jEnded = ""
        jFrame = undefined
      ) catch ()
    ),

    fn preRenderFrame = (
      try (
        rendering = true
        if job == undefined do (
          job = "mx" + (substring (((dotNetClass "System.Guid").NewGuid()).ToString "N") 1 16)
          jStarted = iso()
          jState = "rendering"
        )
        jFrame = currentTime.frame as integer
        jFrameAt = iso()
        jFrameSec = secs()
        jBeat = jFrameSec
        writeRender()
      ) catch ()
    ),

    fn postRenderFrame = (
      try (
        if job != undefined do (
          local f = if jFrame == undefined then (currentTime.frame as integer) else jFrame
          local took = (secs()) - jFrameSec
          if took < 0 do took = 0
          local thumb = saveThumb f
          append jFrames #(f, took, iso(), thumb)
          if jFrames.count > 300 do deleteItem jFrames 1
          jDone += 1
          if jDone > jTotal do jTotal = jDone
          writeRender()
        )
      ) catch ()
    ),

    fn postRender = (
      try (
        rendering = false
        lastTick = secs()
        if job != undefined do (
          -- Un solo frame: si su miniatura no salio antes, ahora que el render cerro.
          if jFrames.count > 0 and jFrames[jFrames.count][4] == "" do (
            jFrames[jFrames.count][4] = saveThumb jFrames[jFrames.count][1]
          )
          jState = if jDone >= jTotal then "done" else "stopped"
          jEnded = iso()
          writeRender()
          job = undefined
        )
      ) catch ()
    ),

    -- ------------------------------------------------------------------
    -- Tiempo de trabajo

    fn workPath d = (dir + "work-" + d + "-" + (pid as string) + ".json"),

    fn writeWork = (
      if day == "" do return false
      local ss = stringStream ""
      format "{\"v\":1,\"sv\":%,\"day\":%,\"pid\":%,\"scenes\":[" version (js day) pid to:ss
      for i = 1 to wPaths.count do (
        if i > 1 do format "," to:ss
        format "{\"path\":%,\"name\":%,\"secs\":%,\"first\":%,\"last\":%}" (js wPaths[i]) (js wNames[i]) wSecs[i] (js wFirst[i]) (js wLast[i]) to:ss
      )
      format "]}" to:ss
      wDirty = false
      wSaved = secs()
      writeFile (workPath day) (ss as string)
    ),

    fn addWork n = (
      local d = today()
      if d != day do (
        if wDirty do writeWork()
        day = d
        wPaths = #(); wNames = #(); wSecs = #(); wFirst = #(); wLast = #()
      )
      local k = sceneKey()
      local i = findItem wPaths k
      local t = iso()
      if i == 0 then (
        append wPaths k; append wNames (sceneLabel()); append wSecs n; append wFirst t; append wLast t
      ) else (
        wSecs[i] += n
        wNames[i] = sceneLabel()
        wLast[i] = t
      )
      wDirty = true
    ),

    -- Con 3ds Max al frente y uso en el ultimo paso. Sin la ayuda de Windows
    -- (no compilo): el viewport se redibujo y el mouse se movio.
    fn usedNow = (
      if native != undefined then (
        try ((native.Foreground()) and ((native.IdleMs()) < 10500)) catch (false)
      ) else (
        local m = try (mouse.screenpos) catch (undefined)
        local moved = m != undefined and lastMouse != undefined and m != lastMouse
        lastMouse = m
        local r = redrawn
        redrawn = false
        moved and r
      )
    ),

    fn tick = (
      try (
        local now = secs()
        local gap = now - lastTick
        lastTick = now
        -- Mientras renderiza no cuenta; una senal de vida cada minuto si 3ds Max responde.
        if rendering then (
          if job != undefined and now - jBeat >= 60 do (jBeat = now; writeRender())
          grace = 0
        ) else (
          if gap > 15 or gap < 0 do gap = 10
          if usedNow() then (
            addWork (gap + grace)
            grace = 0
            lastInput = now
          ) else if now - lastInput <= 60 then (
            grace += gap
          ) else grace = 0
        )
        if wDirty and now - wSaved >= 60 do writeWork()
      ) catch ()
    ),

    fn onRedraw = (redrawn = true),

    -- ------------------------------------------------------------------

    fn compileNative = (
      local src = "using System; using System.Runtime.InteropServices;\n" + \
        "public class AtrioMaxNative {\n" + \
        "  [StructLayout(LayoutKind.Sequential)] struct LASTINPUTINFO { public uint cbSize; public uint dwTime; }\n" + \
        "  [DllImport(\"user32.dll\")] static extern bool GetLastInputInfo(ref LASTINPUTINFO p);\n" + \
        "  [DllImport(\"user32.dll\")] static extern IntPtr GetForegroundWindow();\n" + \
        "  [DllImport(\"user32.dll\")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);\n" + \
        "  [DllImport(\"kernel32.dll\")] static extern uint GetCurrentProcessId();\n" + \
        "  public int IdleMs() { LASTINPUTINFO i = new LASTINPUTINFO(); i.cbSize = (uint)Marshal.SizeOf(i); if (!GetLastInputInfo(ref i)) return int.MaxValue; return (int)unchecked((uint)Environment.TickCount - i.dwTime); }\n" + \
        "  public bool Foreground() { uint p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p == GetCurrentProcessId(); }\n" + \
        "}\n"
      local made = undefined
      -- 3ds Max 2026 y despues (.NET 8): su propio compilador.
      try (
        local asm = (dotNetClass "CSharpUtilities.CSharpCompilationHelper").Compile src #()
        if asm != undefined do made = asm.CreateInstance "AtrioMaxNative"
      ) catch (made = undefined)
      -- 3ds Max 2025 y antes (.NET Framework).
      if made == undefined do try (
        local prov = dotNetObject "Microsoft.CSharp.CSharpCodeProvider"
        local opts = dotNetObject "System.CodeDom.Compiler.CompilerParameters"
        opts.GenerateInMemory = true
        opts.ReferencedAssemblies.Add "System.dll"
        local res = prov.CompileAssemblyFromSource opts #(src)
        if res.Errors.Count == 0 do made = res.CompiledAssembly.CreateInstance "AtrioMaxNative"
      ) catch (made = undefined)
      made
    ),

    -- Archivos de mas de 14 dias (la isla ya los mando o ya no importan).
    fn cleanOld = (
      try (
        local D = dotNetClass "System.IO.Directory"
        local F = dotNetClass "System.IO.File"
        local old = ((dotNetClass "System.DateTime").Now).AddDays (-14)
        for p in (D.GetFiles dir "*.json") do if ((F.GetLastWriteTime p).CompareTo old) < 0 do try (F.Delete p) catch ()
        for p in (D.GetFiles thumbs "*.jpg") do if ((F.GetLastWriteTime p).CompareTo old) < 0 do try (F.Delete p) catch ()
      ) catch ()
    ),

    fn start = (
      inv = (dotNetClass "System.Globalization.CultureInfo").InvariantCulture
      utf8 = dotNetObject "System.Text.UTF8Encoding" false
      clockSw = dotNetObject "System.Diagnostics.Stopwatch"
      clockSw.Start()
      pid = ((dotNetClass "System.Diagnostics.Process").GetCurrentProcess()).Id
      dir = (systemTools.getEnvVariable "LOCALAPPDATA") + "\\DynamicAtrio\\max\\"
      thumbs = dir + "thumbs\\"
      makeDir thumbs all:true
      cleanOld()
      native = compileNative()
      if native == undefined do registerRedrawViewsCallback AtrioMaxRedraw
      callbacks.removeScripts id:#atrioMax
      callbacks.addScript #preRender "try (AtrioMaxState.preRender()) catch ()" id:#atrioMax
      callbacks.addScript #preRenderFrame "try (AtrioMaxState.preRenderFrame()) catch ()" id:#atrioMax
      callbacks.addScript #postRenderFrame "try (AtrioMaxState.postRenderFrame()) catch ()" id:#atrioMax
      callbacks.addScript #postRender "try (AtrioMaxState.postRender()) catch ()" id:#atrioMax
      callbacks.addScript #preSystemShutdown "try (AtrioMaxState.writeWork()) catch ()" id:#atrioMax
      callbacks.addScript #filePreOpen "try (AtrioMaxState.writeWork()) catch ()" id:#atrioMax
      -- Cada 10 s, solo para el reloj de trabajo: lee dos numeros de Windows y nada mas.
      timer = dotNetObject "System.Windows.Forms.Timer"
      timer.interval = 10000
      dotnet.addEventHandler timer "Tick" AtrioMaxTick
      dotnet.setLifetimeControl timer #dotnet
      lastTick = secs()
      timer.start()
    ),

    fn stop = (
      try (timer.stop()) catch ()
      try (callbacks.removeScripts id:#atrioMax) catch ()
      try (unregisterRedrawViewsCallback AtrioMaxRedraw) catch ()
      try (if wDirty do writeWork()) catch ()
    )
  )

  fn AtrioMaxRedraw = (try (if AtrioMaxState != undefined do AtrioMaxState.onRedraw()) catch ())
  fn AtrioMaxTick = (try (if AtrioMaxState != undefined do AtrioMaxState.tick()) catch ())

  try (
    AtrioMaxState = AtrioMaxS()
    AtrioMaxState.start()
    format "Dynamic Atrio: 3ds Max conectado (renders y tiempo de trabajo).\n"
  ) catch (
    format "Dynamic Atrio: no se pudo iniciar: %\n" (getCurrentException())
  )
)
