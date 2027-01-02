// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// In-process presentation and layout checks. Only available in a preview build.
export async function runPreview({vm,view,dialog,$,act,go,save,mutate,playground,closeModal,appearance,currentPage}){
  const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
  const report={frames:[],issues:[],width:innerWidth,height:innerHeight,scale:devicePixelRatio};
  function check(condition,description){if(!condition)throw Error(description)}
  async function readyEstimate(description){
    for(let i=0;i<100&&['idle','pending'].includes(vm.estimateStatus);i++)await wait(100);
    check(vm.estimateStatus==='ready'&&vm.estimate?.fits&&dialog.querySelector('[data-action=start]')&&!dialog.querySelector('[data-action=start]').disabled,
      description+' estimate: '+vm.estimateStatus+(vm.estimateError?' · '+vm.estimateError:''));
  }
  async function frame(name){
    $('toast').hidden=true;
    await wait(340);
    const root=dialog.open?dialog:document.body;
    for(const node of root.querySelectorAll('button,h1,h2,.expert-row,select,.hb-node,.hb-toolbar')){
      if(!node.getClientRects().length || node.closest('[hidden]'))continue;
      const r=node.getBoundingClientRect();
      if(r.right>innerWidth+1 || r.left< -1 || (!node.matches('.hb-node')&&node.scrollWidth>node.clientWidth+3)){
        if(report.issues.length<16)report.issues.push(name+' '+node.className+' '+node.textContent.trim().slice(0,20));
      }
    }
    await new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>reject(Error('Frame timeout')),8000);
      window.frameDone=()=>{clearTimeout(timer);resolve()};
      window.ipc.postMessage('frame:'+name);
    });
    report.frames.push(name);
  }
  try{
    appearance('en','dark');go('home');
    await act('device-auto');
    check(vm.trainingDevice==='auto'&&localStorage.trainingDevice==='auto','Auto training preference');
    if(window.previewMode==='walkthrough'){
      // Timed captures come from the same renderer and commands as normal use.
      const show=async(name)=>{await frame(name)};
      await show('01-home');
      await act('demo');check(vm.state.training?.device==='cpu','Auto demo uses CPU');await show('02-demo');
      go('experts');await show('03-experts');
      await act('train-2');await show('04-data');
      await act('next');await act('profile-balanced');check(dialog.querySelector('[data-action=device-auto]')?.getAttribute('aria-pressed')==='true','Profile Auto selected');await readyEstimate('Walkthrough training');await show('05-profile');
      const expectedEpochs=vm.project.experts[1].epochs+vm.estimate.trainingConfig.epochs;
      await act('start');check(vm.project.experts[1].epochs===expectedEpochs,'Independent training');
      await show('06-trained');
      go('builder');window.canvasTest.action('auto');await show('07-graph');
      window.canvasTest.chooseNode(5);window.canvasTest.revealProperties();await show('08-mean');
      window.canvasTest.action('run');check(currentPage()==='playground','Playground');
      vm.setQuery('');playground();await show('09-playground');
      for(const [i,s] of ['Please','Please send','Please send my','Please send my invoice'].entries()){
        vm.setQuery(s);$('query').value=s;await show('10-type-'+i);
      }
      vm.setComparison('1');playground();await show('11-compare');
      await act('run');check(vm.output.result.active===33161,'Classification');
      await show('12-result');
      go('builder');await show('13-active');
      await save();await show('14-saved');
      report.ok=true;window.ipc.postMessage('report:'+JSON.stringify(report));return;
    }
    await frame('home');
    await act('demo');
    check(vm.project.experts.length===3,'demo');
    check(vm.state.training?.device==='cpu','Auto demo uses CPU');
    await frame('builder');
    check(!view.querySelector('.hb-run').disabled,'Graph validation');
    window.canvasTest.chooseNode(5);window.canvasTest.revealProperties();await frame('properties');
    window.canvasTest.chooseEdge('1-2-0');window.canvasTest.action('delete');
    check(vm.project.graph.edges.length===6,'Delete link');
    window.canvasTest.action('undo');check(vm.project.graph.edges.length===7,'Undo');
    window.canvasTest.action('redo');check(vm.project.graph.edges.length===6,'Redo');
    window.canvasTest.action('auto');check(vm.project.graph.edges.length===7,'Auto Connect');
    window.canvasTest.action('arrange');
    await act('go-experts');await frame('experts');
    await act('go-playground');
    vm.setComparison('1');playground();await act('run');
    check(vm.output?.result.trace.length===6 && vm.output.baseline.active<vm.output.result.active,'Prediction and comparison');
    await frame('playground');
    go('builder');await frame('active');
    await save();check(!vm.dirty,'Save');
    await act('go-settings');
    const deviceButton=mode=>view.querySelector(`[data-action=device-${mode}]`);
    check(deviceButton('auto')?.getAttribute('aria-pressed')==='true','Settings Auto selected');
    check(deviceButton('gpu')?.disabled===!vm.trainingGpuAvailable,'GPU option follows hardware');
    check(!/Microsoft Basic (Render Driver|Display Adapter)/i.test(vm.hw.trainingGpu||''),'Software fallback excluded from training GPU');
    await act('device-cpu');
    check(vm.trainingDevice==='cpu'&&localStorage.trainingDevice==='cpu'&&deviceButton('cpu')?.getAttribute('aria-pressed')==='true','CPU preference persists');
    await act('device-auto');
    check(vm.trainingDevice==='auto'&&localStorage.trainingDevice==='auto','Restore Auto');
    await frame('settings');
    await act('about');
    check(dialog.open && dialog.textContent.includes('me@olegfed.ru'),'Copyright contact');
    check(dialog.querySelector('.terms')?.textContent==='GPLv3 + Commercial License','License options');
    check($('licenseText').textContent.includes('END OF TERMS AND CONDITIONS'),'Full GPL');
    check($('thirdPartyText').textContent.includes('webview2-com'),'Dependencies');
    await frame('about');closeModal();
    appearance('ru','light');go('builder');await frame('builder-ru');
    go('experts');await frame('experts-ru');
    await act('add');$('expertName').value='Поддержка';await frame('wizard-ru');
    await act('next');await act('next');await act('profile-custom');
    const epochs=$('cfg-epochs'), oldEpochs=epochs.value;
    epochs.value='17';await act('device-cpu');
    check($('cfg-epochs')===epochs&&epochs.value==='17','Device selection preserves custom profile');
    epochs.value=oldEpochs;await act('device-auto');await frame('custom-ru');
    const startButton=dialog.querySelector('[data-action=start]').getBoundingClientRect();
    check(startButton.bottom<=innerHeight && startButton.top>0,'Primary action visible at high zoom');
    closeModal();
    go('playground');await frame('playground-ru');
    go('settings');await frame('settings-ru');
    await act('about');check(dialog.querySelector('.terms')?.textContent==='GPLv3 + коммерческая лицензия','Russian license options');await frame('about-ru');closeModal();
    go('home');await frame('home-ru');
    appearance('en','dark');go('home');
    await act('create');$('projectName').value='Scratch';await act('new');
    check(vm.project.experts.length===0,'New project');
    for(const [name,kind] of [['Words','word'],['Letters','char']]){
      await act('add');$('expertName').value=name;await act('kind-'+kind);await act('next');await act('next');
      check($('validationPercent').value==='20','Default validation split');
      await act('device-'+(kind==='word'?'cpu':'auto'));
      await readyEstimate('New '+kind+' training');
      const plan=vm.estimate;
      check(plan.trainingConfig.epochs>0&&plan.optimizerSteps>0&&plan.validationSamples>0,'Effective adaptive profile '+kind);
      await act('start');
      check(vm.state.training?.device==='cpu','CPU training result '+kind);
      check(vm.project.experts.at(-1)?.name===name,'Train '+name);
      check(vm.project.experts.at(-1).epochs===plan.trainingConfig.epochs,'Planned epochs '+kind);
      check(vm.project.experts.at(-1).learning?.history?.at(-1)?.validation!=null,'Actual validation metrics '+kind);
    }
    go('builder');window.canvasTest.action('auto');check(vm.project.graph.nodes.length===5,'Connect scratch project');
    const prediction=await vm.predict('Please send a receipt');
    const scratchParams=vm.project.experts.reduce((sum,e)=>sum+e.params,0);
    check(scratchParams===131334&&prediction.result.active===scratchParams&&prediction.result.total===scratchParams,'Run scratch graph with ordered text features');
    go('experts');await act('duplicate-1');check(vm.project.experts.length===3,'Duplicate');
    await act('export-2');await act('import');check(vm.project.experts.length===4,'Import');
    await mutate('remove',{id:4});check(vm.project.experts.length===3,'Remove');
    vm.dirty=false;await act('open');check(vm.project.name==='Help desk'&&vm.project.graph.nodes.length===6,'Reload');
    await act('test-1');vm.setQuery('Where is my delivery?');playground();await act('run');
    check(vm.output.result.trace.length===3,'Single expert test');

    // Test the new work against the same saved models, including restoration.
    go('builder');await wait(380);
    const aggregate=vm.project.graph.nodes.find(n=>n.kind==='aggregate').id;
    window.canvasTest.action('variants');
    check(await window.canvasTest.saveVariant('Mean'),'Save named graph');
    await frame('variants');
    window.canvasTest.action('variants');
    window.canvasTest.chooseNode(aggregate);
    const fit=window.canvasTest.trainMixture();
    check(dialog.open&&dialog.textContent.includes('Auto'),'Confirm joint training mode');
    await act('approve');
    check(await fit && vm.project.mixture?.params>0,'Train neural gate');
    check(vm.state.training?.device==='cpu','Joint Auto training result');
    check(vm.project.experts.every(e=>e.epochs===20),'Update participating experts');
    vm.selectSystem('graph');vm.setQuery('Please send my invoice');go('playground');await act('run');
    const weights=vm.output.result.trace.filter(s=>s.weight!=null).map(s=>s.weight);
    check(weights.length===3&&Math.abs(weights.reduce((a,b)=>a+b)-1)<1e-5,'Normalized gate weights');
    await frame('mixture');
    await act('evaluate-demo');
    check(vm.evaluation?.systems.length===2&&vm.evaluation.systems[0].total===24,'Held-out comparison');
    await frame('comparison');
    vm.selectSystem('reply');playground();$('query').value='Please send my invoice';await act('run');
    check(vm.replies.length===1 && vm.replies[0].class==='Billing','Local generation');
    await frame('replies');
    await save();await act('open');
    check(vm.project.mixture?.experts.length===3 && vm.project.variants.length===1,'Gate and variants reload');
    appearance('ru','light');go('builder');await wait(300);
    window.canvasTest.chooseNode(aggregate);window.canvasTest.revealProperties();await frame('gate-ru');
    check(window.canvasTest.loadVariant('Mean'),'Load saved variant');
    check(vm.project.graph.nodes.find(n=>n.kind==='aggregate').mode==='mean','Return to averaging');
    window.canvasTest.action('undo');
    check(vm.project.graph.nodes.find(n=>n.kind==='aggregate').mode==='mixture','Undo variant change');
    check(await window.canvasTest.removeVariant('Mean'),'Remove variant');
    go('experts');await act('train-1');await act('next');await act('profile-custom');
    $('cfg-epochs').value='1';$('cfg-epochs').dispatchEvent(new Event('input',{bubbles:true}));
    $('cfg-checkpoint').value='1';$('cfg-checkpoint').dispatchEvent(new Event('input',{bubbles:true}));
    await readyEstimate('Checkpoint training');await act('start');
    check(vm.state.checkpoints.length===1,'Project checkpoint');
    go('home');view.querySelector('details').open=true;await frame('checkpoints-ru');
    if(vm.trainingGpuAvailable){
      go('settings');await act('device-gpu');
      check(vm.trainingDevice==='gpu'&&localStorage.trainingDevice==='gpu','GPU preference persists');
      go('experts');await act('train-2');await act('next');await act('profile-fast');
      await readyEstimate('GPU retraining');
      const targetEpochs=vm.project.experts[1].epochs+vm.estimate.trainingConfig.epochs;
      await act('start');
      const info=vm.state.training;
      check(info.device==='gpu'&&info.adapter&&info.bufferBytes>0,'Actual GPU training');
      check(vm.project.experts[1].epochs===targetEpochs,'GPU expert epochs');
      report.gpu={device:info.device,bufferBytes:info.bufferBytes};
      go('settings');await act('device-auto');
    }
    // Directed numerical and text flows use the same local expert weights.
    vm.dirty=false;appearance('en','dark');go('home');await act('device-auto');
    check(Boolean(view.querySelector('[data-action=demo-network]')),'Network demo discovery');
    check(Boolean(view.querySelector('[data-action=demo-text]')),'Text demo discovery');
    await act('demo-network');
    check(vm.project.demoScenario==='network'&&vm.project.experts.length===4,'Network demo experts');
    check(vm.project.graph.rounds===6 && vm.project.graph.nodes.some(n=>n.kind==='memory'),'Recurrent network topology');
    await wait(380);
    const memory=vm.project.graph.nodes.find(n=>n.kind==='memory');
    window.canvasTest.chooseNode(memory.id);window.canvasTest.revealProperties();
    await frame('network-builder');
    check(!view.querySelector('.hb-run').disabled,'Network graph validated');
    go('experts');await frame('network-experts');
    go('playground');
    check(!$('compare')&&$('query').value.includes('load'),'Named JSON input and no legacy comparison');
    const loadField=view.querySelector('[data-named-input=load]');
    check(loadField?.getClientRects().length>0&&loadField.type==='number'&&loadField.min==='-1'&&loadField.max==='1'&&!$('queryAdvanced').open,'Visible numerical form, JSON collapsed');
    check(Number(loadField.value)===.72,'Example load is rendered');
    await act('run');
    const net=vm.output.result;
    check(net.rounds===6&&Object.keys(net.values||{}).sort().join(',')==='margin,risk','Named numerical outputs');
    check(net.trace.filter(step=>step.kind==='memory').length===6,'Memory trace executes each round');
    check(view.querySelector('.signal-values')&&view.querySelectorAll('.trace-round').length===6,'Numerical result and recurrent trace rendered');
    loadField.value='0.1';loadField.dispatchEvent(new Event('input',{bubbles:true}));
    check(JSON.parse($('query').value).load===.1&&JSON.parse(vm.text).load===.1&&!vm.output,'Number edits update JSON and invalidate output');
    await act('run');
    check(Object.keys(net.values).some(name=>Math.abs(net.values[name]-vm.output.result.values[name])>1e-5),'Numerical field changes the prediction');
    $('queryAdvanced').open=true;
    const raw=JSON.parse($('query').value);raw.load=.2;raw.extra=.25;
    $('query').value=JSON.stringify(raw);$('query').dispatchEvent(new Event('input',{bubbles:true}));
    check(Number(loadField.value)===.2,'JSON edits update number fields');
    loadField.value='.3';loadField.dispatchEvent(new Event('input',{bubbles:true}));
    check(JSON.parse($('query').value).extra===.25,'Additional channels preserved by form');
    const clean=JSON.parse($('query').value);delete clean.extra;
    $('query').value=JSON.stringify(clean);$('query').dispatchEvent(new Event('input',{bubbles:true}));
    await act('inputExample');
    check(Number(loadField.value)===.72&&JSON.parse(vm.text).load===.72&&!$('queryAdvanced').open,'Restore numerical example');
    check(document.activeElement.matches('[data-named-input]'),'Example focuses a visible number input');
    await act('run');
    check(Object.keys(net.values).every(name=>Math.abs(net.values[name]-vm.output.result.values[name])<1e-5),'Restored example reproduces output');
    await frame('network-result');
    go('builder');await wait(380);
    await frame('network-active');
    appearance('ru','light');go('builder');await wait(180);
    check(view.textContent.includes('Раунды')&&view.textContent.includes('Проверить граф'),'Russian HREN flow controls');
    await frame('network-ru');
    appearance('en','dark');go('builder');await wait(180);
    const rounds=view.querySelector('[data-hb-rounds]');
    rounds.value='4';rounds.dispatchEvent(new Event('change',{bubbles:true}));
    check(vm.project.graph.rounds===4,'Change recurrence rounds');
    await wait(300);
    check(await window.canvasTest.saveVariant('Four rounds'),'Save recurrent variant');
    window.canvasTest.action('undo');check(vm.project.graph.rounds===6,'Undo recurrence rounds');
    go('playground');await act('evaluate-demo');
    check(vm.evaluation?.task==='signal'&&vm.evaluation.systems.length>=2,'Numerical held-out comparison');
    check(vm.evaluation.systems.every(system=>Number.isFinite(system.mae)&&Number.isFinite(system.rmse)),'Numerical evaluation metrics');
    await frame('network-evaluation');

    vm.dirty=false;go('home');await act('demo-text');
    check(vm.project.demoScenario==='text-flow'&&vm.project.experts.length===2&&vm.project.experts.every(e=>e.kind==='reply'),'Learned text chain');
    await wait(380);
    const replyTokens=view.querySelector('[data-hb-reply-tokens]');
    const initialTokens=vm.project.graph.reply_tokens??64;
    check(replyTokens?.getClientRects().length>0&&Number(replyTokens.value)===initialTokens,'Reply token limit visible');
    const chosenTokens=initialTokens===8?12:8;
    replyTokens.value=String(chosenTokens);replyTokens.dispatchEvent(new Event('change',{bubbles:true}));
    check(vm.project.graph.reply_tokens===chosenTokens,'Set reply token limit');
    window.canvasTest.action('undo');check((vm.project.graph.reply_tokens??64)===initialTokens,'Undo reply token limit');
    window.canvasTest.action('redo');check(vm.project.graph.reply_tokens===chosenTokens,'Redo reply token limit');
    await wait(380);await frame('text-flow-builder');
    go('playground');await act('run');
    check(vm.output?.result.text?.trim()==='check tracking','Generated action from composed text experts');
    check(vm.output.result.trace.filter(step=>step.expert&&step.text).length===2,'Text flows between trained experts');
    check(view.querySelector('.generated-output')?.textContent.includes('check tracking'),'Generated text displayed');
    await frame('text-flow-result');
    await act('evaluate-demo');
    check(vm.evaluation?.task==='reply'&&Number.isFinite(vm.evaluation.systems[0].accuracy),'Text response evaluation');
    await frame('text-flow-evaluation');

    go('experts');await act('add');$('expertName').value='Sensor';await act('kind-signal');await act('next');
    const install=dialog.querySelector('[data-action="installVision-local"]');
    check(install && dialog.querySelector('[data-action="installVision-download"]'),'Two explicit model installation choices');
    const encoder=install.closest('details');
    encoder.open=true;
    encoder.scrollIntoView({block:'start'});
    const sources=dialog.querySelectorAll('[data-action^="loadDeit-"]');
    check(sources.length===3&&[...sources].every(b=>b.disabled),'No implicit weight download in visual sources');
    await frame('vision-setup');
    encoder.open=false;
    await act('next');
    const capacity=$('architectureCapacity');capacity.value='custom';capacity.dispatchEvent(new Event('change',{bubbles:true}));
    const layers=$('architectureLayers');layers.value='512, 256';layers.dispatchEvent(new Event('input',{bubbles:true}));
    $('architectureActivation').value='relu';$('architectureActivation').dispatchEvent(new Event('change',{bubbles:true}));
    await act('device-cpu');check($('architectureLayers')===layers&&layers.value==='512, 256','New signal architecture preserved');
    await readyEstimate('Larger architecture');
    check(vm.estimate?.fits&&vm.estimate.params>100000&&vm.estimate.architecture.layers.join(',')==='512,256','Larger architecture resource estimate fits');
    $('architectureEstimate').scrollIntoView({block:'end'});
    await frame('signal-profile');
    const capacityStart=dialog.querySelector('[data-action=start]').getBoundingClientRect();
    check(capacityStart.bottom<=innerHeight&&capacityStart.top>0,'New profile primary action visible');
    await act('profile-fast');await readyEstimate('Larger architecture training');await act('start');
    const newSignal=vm.project.experts.at(-1);
    check(newSignal.kind==='signal'&&newSignal.architecture?.layers.join(',')==='512,256'&&newSignal.architecture.activation==='relu'&&newSignal.inputs?.length>0,'Train new numeric expert at selected architecture');
    await act('add');$('expertName').value='Response';await act('kind-reply');await act('next');
    check(dialog.textContent.includes('text,response'),'Reply CSV schema');
    dialog.querySelector('details').open=true;
    check(dialog.querySelector('[data-action=csv-text]')&&dialog.querySelector('[data-action=loadUrl]'),'Self-learning sources');
    const dataNext=dialog.querySelector('[data-action=next]').getBoundingClientRect();
    check(dataNext.top>0&&dataNext.bottom<=innerHeight,'Data source primary action visible');
    await frame('reply-data');
    await act('csv-text');
    check(dialog.querySelector('.data-preview')&&dialog.textContent.includes('Sample.txt'),'Self-supervised corpus preview');
    await act('next');await act('profile-fast');await readyEstimate('Self-supervised corpus');
    check(vm.estimate.validationSamples>0&&vm.estimate.optimizerSteps>0,'Self-supervised training plan');
    await frame('self-learning-profile');
    await act('start');
    const corpus=vm.project.experts.at(-1);
    check(corpus.name==='Response'&&corpus.learning?.source==='self-text'&&Number.isFinite(corpus.learning.history.at(-1)?.validation?.loss),'Self-supervised training and validation');
    await act('menu-'+corpus.id);
    check(dialog.textContent.includes('Training quality')&&dialog.textContent.includes('Validation'),'Training quality shown');
    const validation=dialog.querySelector('.validation-metrics').getBoundingClientRect();
    check(validation.top>0&&validation.bottom<=dialog.querySelector('.body').getBoundingClientRect().bottom+1,'Validation metric visible without scrolling');
    await frame('self-learning-quality');closeModal();
    await act('device-auto');
    report.ok=true;
  }catch(e){report.error=e.message;report.at=String(e.stack).slice(0,500)}
  window.ipc.postMessage('report:'+JSON.stringify(report));
}
