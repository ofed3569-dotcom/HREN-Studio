// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

// In-process presentation and layout checks. Only available in a preview build.
export async function runPreview({vm,view,dialog,$,act,go,save,mutate,playground,closeModal,appearance,currentPage}){
  const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
  const report={frames:[],issues:[],width:innerWidth,height:innerHeight,scale:devicePixelRatio};
  function check(condition,description){if(!condition)throw Error(description)}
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
    if(window.previewMode==='walkthrough'){
      // Timed captures come from the same renderer and commands as normal use.
      const show=async(name)=>{await frame(name)};
      await show('01-home');
      await act('demo');await show('02-demo');
      go('experts');await show('03-experts');
      await act('train-2');await show('04-data');
      await act('next');await act('profile-balanced');await show('05-profile');
      await act('start');check(vm.project.experts[1].epochs===24,'Independent training');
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
    await act('go-settings');await frame('settings');
    await act('about');
    check(dialog.open && dialog.textContent.includes('me@olegfed.ru'),'Copyright contact');
    check(dialog.querySelector('.terms')?.textContent==='GPLv3 + Commercial License','License options');
    check($('licenseText').textContent.includes('END OF TERMS AND CONDITIONS'),'Full GPL');
    check($('thirdPartyText').textContent.includes('webview2-com'),'Dependencies');
    await frame('about');closeModal();
    appearance('ru','light');go('builder');await frame('builder-ru');
    go('experts');await frame('experts-ru');
    await act('add');$('expertName').value='Поддержка';await frame('wizard-ru');
    await act('next');await act('next');await act('profile-custom');await frame('custom-ru');closeModal();
    go('playground');await frame('playground-ru');
    go('settings');await frame('settings-ru');
    await act('about');check(dialog.querySelector('.terms')?.textContent==='GPLv3 + коммерческая лицензия','Russian license options');await frame('about-ru');closeModal();
    go('home');await frame('home-ru');
    appearance('en','dark');go('home');
    await act('create');$('projectName').value='Scratch';await act('new');
    check(vm.project.experts.length===0,'New project');
    for(const [name,kind] of [['Words','word'],['Letters','char']]){
      await act('add');$('expertName').value=name;await act('kind-'+kind);await act('next');await act('next');
      await act('start');
      check(vm.project.experts.at(-1)?.name===name,'Train '+name);
    }
    go('builder');window.canvasTest.action('auto');check(vm.project.graph.nodes.length===5,'Connect scratch project');
    const prediction=await vm.predict('Please send a receipt');check(prediction.result.active===16646,'Run scratch graph');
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
    check(dialog.open,'Confirm joint training');
    await act('approve');
    check(await fit && vm.project.mixture?.params>0,'Train neural gate');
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
    $('cfg-epochs').value='1';$('cfg-checkpoint').value='1';await act('start');
    check(vm.state.checkpoints.length===1,'Project checkpoint');
    go('home');view.querySelector('details').open=true;await frame('checkpoints-ru');
    report.ok=true;
  }catch(e){report.error=e.message;report.at=String(e.stack).slice(0,500)}
  window.ipc.postMessage('report:'+JSON.stringify(report));
}
