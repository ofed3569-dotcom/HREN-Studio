// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// Presentation state and commands. The Rust session owns weights and validation.
// This module can run in Node without a DOM, WebView2 or a native process.
export function preset(profile) {
  const epochs = {fast: 5, balanced: 12, quality: 32}[profile];
  if (!epochs) throw new RangeError('profile');
  return {epochs, batch: 16, optimizer: 'adam', rate: .01, checkpoint: 0, accumulation: 1};
}

export const ARCHITECTURE_CAPACITIES = Object.freeze({
  compact: Object.freeze([32]),
  medium: Object.freeze([128, 64]),
  deep: Object.freeze([256, 128, 64]),
  large: Object.freeze([2048, 1024, 512]),
  high: Object.freeze([4096, 2048, 1024])
});
const RESIDUAL_CAPACITIES = Object.freeze({
  compact: Object.freeze([32, 32]),
  medium: Object.freeze([128, 128, 128]),
  deep: Object.freeze([512, 512, 512]),
  large: Object.freeze([2048, 2048, 2048]),
  high: Object.freeze([3072, 3072, 3072])
});

export function capacityLayers(name,family='dense') {
  return (family==='residual'?RESIDUAL_CAPACITIES:ARCHITECTURE_CAPACITIES)[name]?.slice();
}

export function validateArchitecture(architecture) {
  return Boolean(architecture && ['dense', 'residual'].includes(architecture.family) &&
    ['tanh', 'relu', 'leaky_relu'].includes(architecture.activation) &&
    Array.isArray(architecture.layers) && architecture.layers.length >= 1 && architecture.layers.length <= 32 &&
    architecture.layers.every(width => Number.isInteger(width) && width >= 1 && width <= 32768) &&
    (architecture.family!=='residual' || (architecture.layers.length>=2 &&
      architecture.layers.every(width=>width===architecture.layers[0]))));
}

export function parseLayerWidths(text) {
  if(typeof text!=='string')return null;
  const values = text.split(',').map(piece => piece.trim());
  if (!values.every(value => /^\d+$/.test(value))) return null;
  const layers = values.map(Number);
  return validateArchitecture({family:'dense', activation:'tanh', layers}) ? layers : null;
}

export function expertArchitecture(expert) {
  const architecture = expert?.architecture;
  return validateArchitecture(architecture) ?
    {family:architecture.family, activation:architecture.activation, layers:architecture.layers.slice()} :
    {family:'dense', activation:'tanh', layers:[expert?.width ?? 32]};
}

export function capacityFor(layers,family='dense') {
  return Object.entries(family==='residual'?RESIDUAL_CAPACITIES:ARCHITECTURE_CAPACITIES).find(([,candidate]) =>
    candidate.length===layers.length && candidate.every((width,i)=>width===layers[i]))?.[0] || 'custom';
}

export function expertDraft(expert) {
  const architecture = expertArchitecture(expert);
  return {
    id: expert?.id, kind: expert?.kind ?? 'hybrid', name: expert?.name ?? '',
    source: expert?.samples ? 'current' : 'example',
    profile: expert ? 'custom' : 'balanced',
    config: expert ? {...expert.config} : preset('balanced'),
    validationPercent: expert ? 0 : 20,
    seed: expert?.learning?.seed ?? 42,
    width: expert?.width ?? 32,
    architecture,
    capacity: capacityFor(architecture.layers,architecture.family),
    layerText: architecture.layers.join(', '),
    csv: null
  };
}

export function feedbackDraft(expert, text, label) {
  if (!expert?.epochs || typeof text!=='string' || !text.trim() ||
      typeof label!=='string' || !label.trim()) return null;
  if (expert.kind==='signal') {
    const values=parseNamedQuery(label), fields=expert.labels || [];
    if (!values || Object.keys(values).length!==fields.length ||
        !fields.every(name=>Number.isFinite(values[name])&&Math.abs(values[name])<=1)) return null;
    label=JSON.stringify(values);
  } else if (expert.kind!=='reply' && !expert.labels?.includes(label)) return null;
  return {id:expert.id, source:'feedback', sample:{text,label},
    config:{...preset('fast'),...expert.config,epochs:5},
    profile:'custom',validationPercent:0,seed:expert.learning?.seed??42};
}

const TRAINING_COMMANDS = new Set(['add', 'train', 'resume', 'trainMixture', 'trainGoal']);
const TRAINING_DEVICES = new Set(['auto', 'cpu', 'gpu']);

export const VISION_FIELDS = Object.freeze(Array.from({length:192},(_,i)=>`deit_${String(i).padStart(3,'0')}`));
const VISION_FIELD_SET = new Set(VISION_FIELDS);
export const isVisionField = name => VISION_FIELD_SET.has(name);
export const isVisionSource = source => ['deit-classes','deit-images','deit-frames','deit-video'].includes(source);
export const isImageSource = source => isVisionSource(source) || ['self-images','self-frames','self-video','image-classes'].includes(source);
export const hasVisionFields = fields => Array.isArray(fields) && fields.length===VISION_FIELDS.length &&
  new Set(fields).size===VISION_FIELDS.length && fields.every(isVisionField);

function queryWithText(text) {
  return parseNamedQuery(text) ?? (text.trimStart().startsWith('{')?null:{text});
}

// JSON.parse accepts duplicate keys, but the flow engine rejects ambiguous
// channels. Refuse to rewrite such a draft from the numerical form.
function uniqueJsonKeys(source) {
  const stack = [];
  for (let i=0; i<source.length; i++) {
    const ch=source[i];
    if (ch==='{') stack.push({keys:new Set(), wantsKey:true});
    else if (ch==='[') stack.push(null);
    else if (ch==='}' || ch===']') stack.pop();
    else if (ch===',' && stack.at(-1)) stack.at(-1).wantsKey=true;
    else if (ch==='"') {
      let end=i+1;
      while (end<source.length && source[end]!=='"') end+=source[end]==='\\'?2:1;
      const object=stack.at(-1);
      if (object?.wantsKey) {
        const name=JSON.parse(source.slice(i,end+1));
        if (object.keys.has(name)) return false;
        object.keys.add(name);
        object.wantsKey=false;
      }
      i=end;
    }
  }
  return true;
}

export function parseNamedQuery(text) {
  const source=text.trim();
  if (!source) return {};
  try {
    const parsed=JSON.parse(source, (_key,value)=>{
      if (typeof value==='number' && !Number.isFinite(value)) throw new RangeError('number');
      return value;
    });
    if (!parsed || typeof parsed!=='object' || Array.isArray(parsed) || !uniqueJsonKeys(source)) return null;
    return parsed;
  } catch {
    return null;
  }
}

export function trainingPosition(progress) {
  const hasRows=Number.isFinite(progress.epochRows)&&Number.isFinite(progress.epochTotal)&&progress.epochTotal>0;
  const rows=hasRows?Math.max(0,Math.min(progress.epochRows,progress.epochTotal)):0;
  const position=Math.min(progress.total,progress.done+(hasRows?rows/progress.epochTotal:0));
  const eta=hasRows&&position>0&&Number.isFinite(progress.elapsed)?
    Math.max(0,progress.elapsed*(progress.total-position)/position):progress.eta;
  return {position,eta,hasRows,rows};
}

export class StudioViewModel {
  state = {recent: [], visionReady:false};
  visionInput = null;
  project = null;
  dirty = false;
  hw = {};
  worker = {};
  cuda = false;
  text = '';
  target = 'graph';
  compare = '';
  output = null;
  evaluation = null;
  previous = null;
  active = [];
  chat = [];
  replies = [];
  #revision = 0;
  #request;
  #pending = false;
  #training = null;
  #visual = null;
  #trainingPreference;
  #flowTools;
  #estimateRevision = 0;
  #estimateLane = null;
  estimate = null;
  estimateStatus = 'idle';
  estimateError = '';

  constructor(request, busyMessage = () => 'busy', trainingPreference = 'auto', flowTools = null) {
    this.#request = request;
    this.busyMessage = busyMessage;
    this.#flowTools = flowTools;
    this.#trainingPreference = TRAINING_DEVICES.has(trainingPreference) ? trainingPreference : 'auto';
  }

  get trainingGpuAvailable() {
    return typeof this.hw.trainingGpu === 'string' && this.hw.trainingGpu.trim().length > 0;
  }

  get trainingDevice() {
    return this.#trainingPreference === 'gpu' && !this.trainingGpuAvailable ? 'auto' : this.#trainingPreference;
  }

  setTrainingDevice(device) {
    if (!TRAINING_DEVICES.has(device) || (device === 'gpu' && !this.trainingGpuAvailable)) return false;
    if(this.#trainingPreference!==device) {
      this.#trainingPreference = device;
      this.invalidateEstimate();
    }
    return true;
  }

  isFlowTarget(target = this.target) {
    if (!this.project || !this.#flowTools) return false;
    return target === 'graph' ? this.#flowTools.isFlowGraph(this.project.graph, this.project.experts) :
      this.#flowTools.isFlowExpert(this.project.experts.find(e => String(e.id) === target));
  }

  inputFields(target = this.target) {
    if (!this.project || !this.#flowTools) return [];
    if (target === 'graph') return this.#flowTools.externalFields(this.project.graph, this.project.experts);
    const expert = this.project.experts.find(e => String(e.id) === target);
    return this.#flowTools.isNumericExpert(expert) ? expert.inputs || [] : [];
  }

  visionExpert(target = this.target) {
    if (!this.project) return null;
    const matching = expert => expert?.epochs>0 && ['signal','signal-classifier'].includes(expert.kind) && hasVisionFields(expert.inputs);
    if (target !== 'graph') return this.project.experts.find(e=>String(e.id)===target && matching(e)) ?? null;
    const {graph,experts}=this.project;
    const input=graph.nodes.find(n=>n.kind==='input');
    if (!input || !this.inputFields(target).some(isVisionField)) return null;
    return graph.edges.filter(edge=>edge.from===input.id)
      .map(edge=>graph.nodes.find(node=>node.id===edge.to))
      .filter(node=>node?.kind==='expert')
      .map(node=>experts.find(e=>e.id===node.expert))
      .find(matching) ?? null;
  }

  inputExample(target = this.target) {
    if (!this.isFlowTarget(target)) return '';
    const fields = this.inputFields(target);
    const example = target === 'graph' ? this.project.exampleInput : null;
    if (!fields.length) return example == null ? '' : typeof example === 'string' ? example : JSON.stringify(example);
    let known = example;
    if (typeof known === 'string') {
      try { known = JSON.parse(known); } catch { known = null; }
    }
    const vision=Boolean(this.visionExpert(target));
    const values = Object.fromEntries(fields.filter(name=>!vision||!isVisionField(name)||Number.isFinite(known?.[name]))
      .map(name => [name, Number.isFinite(known?.[name]) ? known[name] : 0.5]));
    if (typeof known?.text === 'string') values.text = known.text;
    return JSON.stringify(values);
  }

  namedQuery() { return parseNamedQuery(this.text); }

  setNamedInput(name, raw) {
    if (name!=='text' && !this.inputFields().includes(name)) return false;
    const values=this.namedQuery();
    if (!values) return false;
    if (raw==='') delete values[name];
    else {
      const decimal=/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(raw);
      const value=name==='text' || !decimal || !Number.isFinite(Number(raw)) ? raw : Number(raw);
      // A computed own property also handles special field names safely.
      Object.defineProperty(values,name,{value,enumerable:true,configurable:true,writable:true});
    }
    this.setQuery(JSON.stringify(values));
    return true;
  }

  useInputExample() {
    const example=this.inputExample();
    const named=this.inputFields().length && parseNamedQuery(example);
    this.setQuery(named ? JSON.stringify({...this.namedQuery(),...named}) : example);
  }

  invalidateEstimate() {
    this.#estimateRevision++;
    this.estimate = null;
    this.estimateStatus = 'idle';
    this.estimateError = '';
  }

  async estimateExpert(draft) {
    const revision = ++this.#estimateRevision;
    const architecture = draft.architecture ?? expertArchitecture(draft);
    this.estimate = null;
    this.estimateError = '';
    if (this.#pending) {
      this.estimateStatus = 'error';
      this.estimateError = this.busyMessage();
      return null;
    }
    if (!validateArchitecture(architecture)) {
      this.estimateStatus = 'invalid';
      return null;
    }
    this.estimateStatus = 'pending';
    const payload = {
      kind:draft.kind, source:draft.source,
      architecture:structuredClone(architecture), config:{...draft.config}, device:this.trainingDevice,
      profile:draft.profile ?? 'custom', validationPercent:draft.validationPercent ?? 0, seed:draft.seed ?? 42
    };
    if (draft.id != null) payload.id = draft.id;
    if (draft.csv) payload.csv = structuredClone(draft.csv);
    // Session commands take an exclusive native lock. Wait for the previous
    // estimate and skip queued drafts superseded before dispatch.
    const previous = this.#estimateLane;
    const dispatch = async () => {
      if (previous) await previous;
      for (let attempt=0; attempt<3; attempt++) {
        if (revision !== this.#estimateRevision || this.#pending) return null;
        try {
          const result = await this.#request('estimate', payload);
          if (revision !== this.#estimateRevision) return null;
          this.estimate = result;
          this.estimateStatus = 'ready';
          return result;
        } catch (error) {
          if (revision !== this.#estimateRevision) return null;
          const message = error?.message || String(error);
          // A separate native validation request can briefly hold the lock.
          // Only the genuine busy response is retryable, and only while current.
          if (message === this.busyMessage() && attempt < 2) {
            await new Promise(resolve => setTimeout(resolve, 80 * (attempt + 1)));
            continue;
          }
          this.estimateStatus = 'error';
          this.estimateError = message;
          return null;
        }
      }
      return null;
    };
    const job = dispatch();
    this.#estimateLane = job;
    try {
      return await job;
    } finally {
      if (this.#estimateLane === job) this.#estimateLane = null;
    }
  }

  async #exclusive(action) {
    if (this.#pending) throw new Error(this.busyMessage());
    this.#pending = true;
    this.invalidateEstimate();
    const lane = this.#estimateLane;
    try {
      // Preserve the immediate dispatch of ordinary commands when no estimate
      // is pending. Otherwise wait for the in-flight native lock to be released.
      if (lane) await lane;
      return await action();
    } finally {
      this.#pending = false;
    }
  }

  #adopt(state, dirty) {
    this.invalidateEstimate();
    this.state = {...state,visionReady:state.visionReady??this.state.visionReady};
    this.visionInput = null;
    this.project = state.project;
    this.dirty = dirty;
    this.active = [];
    this.output = null;
    this.evaluation = null;
    this.replies = [];
    this.previous = null;
    this.compare = '';
    this.target = 'graph';
    this.#revision++;
  }

  async initialize() {
    this.#adopt(await this.#request('state'), false);
  }

  async detectHardware() {
    const {hardware, worker} = await this.#request('hardware');
    this.hw = hardware || {};
    this.worker = worker;
    if (this.#trainingPreference === 'gpu' && !this.trainingGpuAvailable) this.#trainingPreference = 'auto';
  }

  async load(command, args, initialText = '') {
    return this.#exclusive(async () => {
      const payload = command === 'demo' ? {...args, device: this.trainingDevice} : args;
      const state = await this.#request(command, payload);
      if (!state) return null;
      this.#adopt(state, ['demo','new','recover'].includes(command));
      const example = this.project?.exampleInput;
      this.text = example == null ? initialText : typeof example === 'string' ? example : JSON.stringify(example);
      this.chat = [];
      return state;
    });
  }

  async save(copy = false) {
    return this.#exclusive(async () => {
      const snapshot = structuredClone(this.project.graph);
      const saved = await this.#request('save', {graph: snapshot, copy});
      if (saved) {
        this.state = {...saved,visionReady:saved.visionReady??this.state.visionReady};
        this.dirty = JSON.stringify(this.project.graph) !== JSON.stringify(snapshot);
      }
      return saved;
    });
  }

  async editExpert(command, args) {
    return this.#exclusive(async () => {
      const training = TRAINING_COMMANDS.has(command);
      if (training) this.#training = {stopping:false};
      try {
        const payload = {...args, graph: this.project.graph};
        if (training) payload.device = command==='trainGoal'?'cpu':this.trainingDevice;
        delete payload.capacity;
        delete payload.layerText;
        if (command === 'add') {
          if (args.architecture != null) {
            if (!validateArchitecture(args.architecture)) throw new RangeError('architecture');
            payload.architecture = structuredClone(args.architecture);
            delete payload.width;
          } else payload.width = args.width ?? 32;
        } else if (command === 'train') {
          delete payload.width;
          delete payload.architecture;
        }
        const result = await this.#request(command, payload);
        if (result) this.#adopt(result, true);
        return result;
      } finally {
        this.#training = null;
      }
    });
  }

  // These two commands may run while the training request holds the session.
  // Never apply a late response to the next training dialog.
  async trainingProgress() {
    const job = this.#training;
    if (!job) return null;
    const progress = await this.#request('progress');
    return job === this.#training ? progress : null;
  }

  async stopTraining() {
    const job = this.#visual ?? this.#training;
    if (!job || job.stopping) return false;
    job.stopping = true;
    try {
      await this.#request('stop');
      return job === (this.#visual ?? this.#training);
    } catch (error) {
      job.stopping = false;
      throw error;
    }
  }

  async chooseData(draft, source='csv') {
    return this.#exclusive(async () => {
      const file = await this.#request('csv', {kind:draft.kind, source});
      if (!file) return false;
      draft.source = source;
      draft.csv = file;
      this.invalidateEstimate();
      return true;
    });
  }

  async loadUrl(draft, url) {
    let parsed;
    try { parsed=new URL(url.trim()); } catch { throw new RangeError('url'); }
    if(draft.kind!=='reply'||!['http:','https:'].includes(parsed.protocol)||parsed.username||parsed.password)
      throw new RangeError('url');
    return this.#exclusive(async()=>{
      const file=await this.#request('loadUrl',{kind:'reply',url:parsed.href});
      if(!file)return false;
      draft.source='self-url';
      draft.csv=file;
      this.invalidateEstimate();
      return true;
    });
  }

  async installVision(download) {
    return this.#exclusive(async()=>{
      const result=await this.#request('installVision',{download});
      if(result?.ready===true) this.state.visionReady=true;
      return result;
    });
  }

  async #selectVisualData(draft,source,seed,command,payload) {
    return this.#exclusive(async()=>{
      if (isVisionSource(source) && !this.state.visionReady) throw new RangeError('vision_unavailable');
      this.#visual={stopping:false};
      try {
        const file=await this.#request(command,payload);
        if(!file)return false;
        draft.source=source;
        draft.csv=file;
        draft.seed=seed;
        this.invalidateEstimate();
        return true;
      } finally {
        this.#visual=null;
      }
    });
  }

  async loadImages(draft, source, seed=draft.seed??42) {
    return this.#selectVisualData(draft,source,seed,'loadImages',{kind:draft.kind,source,seed});
  }

  async loadVideo(draft, seed=draft.seed??42, source='self-video') {
    const payload={kind:draft.kind,seed};
    if(isVisionSource(source)) payload.source=source;
    return this.#selectVisualData(draft,source,seed,'loadVideo',payload);
  }

  async chooseImage() {
    return this.#exclusive(async()=>{
      const vision=this.visionExpert();
      if(this.target==='graph' && !vision)return null;
      if(vision && !this.state.visionReady) throw new RangeError('vision_unavailable');
      const query=vision?queryWithText(this.text):null;
      if(vision && !query) throw new RangeError('vision_input');
      const revision=this.#revision;
      const data=await this.#request('imageInput',{id:vision?.id??Number(this.target)});
      if(!data||revision!==this.#revision)return null;
      if(vision) {
        const values=typeof data.text==='string'?parseNamedQuery(data.text):null;
        if(!values || !VISION_FIELDS.every(name=>Number.isFinite(values[name])&&Math.abs(values[name])<=1)) throw new RangeError('vision_compute');
        const fields=this.target==='graph'?this.inputFields().filter(isVisionField):vision.inputs;
        for(const name of fields) query[name]=values[name];
        this.setQuery(JSON.stringify(query));
        this.visionInput={name:data.name,tokensPerImage:data.tokensPerImage,dimensions:data.dimensions,elapsedMs:data.elapsedMs};
      } else this.setQuery(data.text);
      return data;
    });
  }

  async exportVisionTokens() {
    if(!this.state.visionReady) throw new RangeError('vision_unavailable');
    return this.#exclusive(()=>this.#request('exportVisionTokens',{}));
  }

  async changeVariant(name, graph) {
    return this.#exclusive(async () => {
      const variants = await this.#request(graph ? 'saveVariant' : 'removeVariant', {name, graph});
      this.project.variants = variants;
      this.dirty = true;
      this.evaluation = null;
      return variants;
    });
  }

  async dropCheckpoint(slot) {
    return this.#exclusive(async () => {
      const items = await this.#request('dropCheckpoint', {slot});
      this.state.checkpoints = items;
      this.state.recovery = items.length > 0;
    });
  }

  async evaluate(demo) {
    return this.#exclusive(async () => {
      const revision = this.#revision;
      const single=this.target==='graph'?null:Number(this.target);
      const result = await this.#request('evaluate', single===null?
        {graph:this.project.graph,demo}:{graph:this.project.graph,single,demo:false});
      if (!result || revision !== this.#revision) return null;
      this.evaluation = result;
      this.output = null;
      this.active = [];
      return result;
    });
  }

  async exportExpert(id) {
    return this.#exclusive(() => this.#request('export', {id}));
  }

  async validateGraph(graph) {
    try {
      const lane = this.#estimateLane;
      if (lane) await lane;
      await this.#request('validate', {graph});
      return null;
    } catch (error) {
      return error.message;
    }
  }

  // Retain a baseline only while the project and its experts are unchanged.
  #invalidate() {
    if (this.output) this.previous = this.output;
    this.output = null;
    this.evaluation = null;
    this.active = [];
    this.#revision++;
  }

  setGraph(graph) {
    this.#invalidate();
    this.visionInput=null;
    this.replies = [];
    this.project.graph = graph;
    if (this.isFlowTarget('graph')) this.compare = '';
    this.dirty = true;
  }

  selectSystem(target) {
    if (this.target !== target) {
      const wasNumeric = this.inputFields().length > 0;
      this.#invalidate();
      this.visionInput=null;
      this.target = target;
      const fields = this.inputFields();
      if (this.isFlowTarget()) {
        this.compare = '';
        if (fields.length) {
          let current;
          try { current = JSON.parse(this.text); } catch { current = null; }
          if (this.visionExpert()) {
            const query=queryWithText(this.text);
            if(query)this.text=JSON.stringify({...parseNamedQuery(this.inputExample()),...query});
          }
          else if (!current || !fields.every(name => Number.isFinite(current[name]))) this.text = this.inputExample();
        }
      }
      if (wasNumeric && !fields.length && target !== 'chat' && target !== 'reply') {
        try {
          const previous = JSON.parse(this.text);
          if (previous && typeof previous === 'object') this.text = typeof previous.text === 'string' ? previous.text : this.inputExample();
        } catch { /* Plain text remains the current query. */ }
      }
    }
  }

  setComparison(id) {
    if (this.compare !== id) this.#invalidate();
    this.compare = this.isFlowTarget('graph') ? '' : id;
  }

  setQuery(text) {
    if (this.text !== text) {
      this.#invalidate();
      this.visionInput=null;
    }
    this.text = text;
  }

  async predict(text) {
    return this.#exclusive(async () => {
      this.setQuery(text);
      const revision = this.#revision;
      const {target, compare, project} = this;
      const graphMode = target === 'graph';
      const baseline = graphMode && !this.isFlowTarget(target) && compare ? Number(compare) : null;
      const data = await this.#request('predict', {
        text, graph: project.graph, single: graphMode ? null : Number(target), compare: baseline
      });
      // A late response cannot overwrite a subsequent edit or selection.
      if (revision !== this.#revision) return null;
      if (this.output) this.previous = this.output;
      this.evaluation = null;
      this.output = {...data, text, target, compare: baseline};
      this.active = graphMode ? [...new Set((data.result.trace || []).map(step => step.id))] : [];
      return data;
    });
  }

  async reply(question, ru) {
    return this.#exclusive(async () => {
      const revision=this.#revision;
      const response=await this.#request('reply',{graph:this.project.graph,text:question,ru});
      if(revision!==this.#revision)return null;
      this.active=response.result.trace.map(step=>step.id);
      this.replies.push({q:question,...response});
      if(this.replies.length>30)this.replies.shift();
      return response;
    });
  }

  async sendMessage(question, options, describe) {
    return this.#exclusive(async () => {
      const context = Array.from(this.chat.map(c => c.q + '\n' + c.a).join('\n')).slice(-7500).join('');
      const cuda = this.cuda;
      const result = await this.#request('chat', {
        question, context, options, tokens: options.length ? 0 : 96, cuda
      });
      this.chat.push({q: question, ...describe(result, cuda)});
      this.worker.loaded = true;
    });
  }

  async release() {
    this.worker = await this.#request('release');
  }
}
