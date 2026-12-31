// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// Presentation state and commands. The Rust session owns weights and validation.
// This module can run in Node without a DOM, WebView2 or a native process.
export function preset(profile) {
  const epochs = {fast: 5, balanced: 12, quality: 32}[profile];
  if (!epochs) throw new RangeError('profile');
  return {epochs, batch: 16, optimizer: 'adam', rate: .01, checkpoint: 0, accumulation: 1};
}

export function expertDraft(expert) {
  return {
    id: expert?.id, kind: expert?.kind ?? 'hybrid', name: expert?.name ?? '',
    source: expert?.samples ? 'current' : 'example',
    profile: expert ? 'custom' : 'balanced',
    config: expert ? {...expert.config} : preset('balanced'),
    width: expert?.width ?? 32,
    csv: null
  };
}

const TRAINING_COMMANDS = new Set(['add', 'train', 'resume', 'trainMixture']);
const TRAINING_DEVICES = new Set(['auto', 'cpu', 'gpu']);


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

export class StudioViewModel {
  state = {recent: []};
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
  #trainingPreference;
  #flowTools;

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
    this.#trainingPreference = device;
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

  inputExample(target = this.target) {
    if (!this.isFlowTarget(target)) return '';
    const fields = this.inputFields(target);
    const example = target === 'graph' ? this.project.exampleInput : null;
    if (!fields.length) return example == null ? '' : typeof example === 'string' ? example : JSON.stringify(example);
    let known = example;
    if (typeof known === 'string') {
      try { known = JSON.parse(known); } catch { known = null; }
    }
    const values = Object.fromEntries(fields.map(name => [name, Number.isFinite(known?.[name]) ? known[name] : 0.5]));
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

  async #exclusive(action) {
    if (this.#pending) throw new Error(this.busyMessage());
    this.#pending = true;
    try {
      return await action();
    } finally {
      this.#pending = false;
    }
  }

  #adopt(state, dirty) {
    this.state = state;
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
        this.state = saved;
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
        if (training) payload.device = this.trainingDevice;
        if (command === 'add') payload.width = args.width ?? 32;
        else if (command === 'train') delete payload.width;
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
    const job = this.#training;
    if (!job || job.stopping) return false;
    job.stopping = true;
    try {
      await this.#request('stop');
      return job === this.#training;
    } catch (error) {
      job.stopping = false;
      throw error;
    }
  }

  async chooseData(draft) {
    return this.#exclusive(async () => {
      const file = await this.#request('csv', {kind: draft.kind});
      if (!file) return false;
      draft.source = 'csv';
      draft.csv = file;
      return true;
    });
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
      const result = await this.#request('evaluate', {graph:this.project.graph, demo});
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
    this.replies = [];
    this.project.graph = graph;
    if (this.isFlowTarget('graph')) this.compare = '';
    this.dirty = true;
  }

  selectSystem(target) {
    if (this.target !== target) {
      const wasNumeric = this.inputFields().length > 0;
      this.#invalidate();
      this.target = target;
      const fields = this.inputFields();
      if (this.isFlowTarget()) {
        this.compare = '';
        if (fields.length) {
          let current;
          try { current = JSON.parse(this.text); } catch { current = null; }
          if (!current || !fields.every(name => Number.isFinite(current[name]))) this.text = this.inputExample();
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
    if (this.text !== text) this.#invalidate();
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
