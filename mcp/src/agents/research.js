function researchBrief(r){
  const task=r.links?.find(l=>l.project==='zakupki')?.task||r.task;
  const draft='Стоит ли участвовать? Проверь условия и сравни цены. Когда будут учтены все расходы, рассчитай прогноз прибыли. Сохрани рекомендацию, расчёт и риски в журнале исследования.';
  const plan=[
    'Исследуй закупку до решения об участии. Веди общий журнал исследования и двигай карточку по этапам, не изменяя статус договора. Сохраняй всё на этой карточке тендера. Переноси на другие доски только по отдельной просьбе пользователя.',
    'Внутренний ID (данные) '+JSON.stringify({id:r.id,registry_id:r.source_key?.split('estore:')[1]})+'. Проверь research_get. Продолжай с последней записи. Повторяй research_get при конфликте версий.',
    'Создавай план через tender_item по одному товару или услуге. В title оставь краткое название. Каждую характеристику из ТЗ сохрани в parameters отдельной парой name и value вместе с единицами и ограничениями. Ссылку на ТЗ запиши в spec_url. Заполни quantity и unit. По найденному предложению обнови эту же строку, укажи поставщика supplier, прямую ссылку на товар url и закупочную цену за единицу unit_kopecks. Проверь рассчитанную сумму price_kopecks. Не подставляй ссылку реестра вместо товара и лимит заказчика вместо цены поставщика. После изменений перечитай research_get. Вопросы, требующие владельца, запиши через personal_task с blocking=true. Для обоснованного отказа вызови research_decline. Участие одобряет владелец.',
    'После каждого этапа и каждой части расчёта записывай через research_update новую заметку, источники, риски, следующий шаг и накопительный расчёт в копейках. Сохраняй revision исследования. Этапы specs → pricing → checking → ready.',
    'Для реестра используй registry_id, для журнала — id. Начни с detail_cached. Проверь время снимков и сверь изменения через detail и offers. Проверь все позиции, единицы, фасовку, ограничения, сроки и адрес. Учти related_purchases из research_get. Ищи подходящие закупки через workspace_search с kind=purchases и on_purchases_board=true. Сверь закупочные цены, поставщиков и завершённые договоры. Отличай цену из предложения от фактических затрат.',
    'Перепроверь открытые вопросы из журнала по актуальным источникам. Запиши подтверждённые условия в note, исключи решённые вопросы из risks и next_action. Сохрани остальные риски.',
    'Не останавливайся на первом пробеле. Меняй запросы, разбирай позиции по очереди, проверяй альтернативы, записывай ссылки, количество, цену и дату проверки. Продолжай поиск, пока остались доступные источники. Ничего не выдумывай.',
    'Проверь доставку, налоги, упаковку, приёмку, штрафы и конкуренцию. Предложи обоснованную цену оферты. Перечисли составляющие расходов и учти каждую нужную закупку один раз. При полном расчёте вычти все расходы из цены оферты. Укажи допущения и самый опасный риск.',
    'Закончи рекомендацией «Участвовать» или «Не участвовать на текущих условиях». В итоговой note обоснуй решение суммами, сроками и пунктами документов. В risks опиши последствия конкретных рисков. В next_action укажи действие, которое следует из решения, и условие его пересмотра. Не оставляй там поручений себе или пользователю повторить доступные проверки.',
    'Если критичный ответ есть только у поставщика или заказчика, подготовь короткий запрос и прими решение по имеющимся фактам. Никому не пиши и не подавай оферту. В ready переводи только при полном расчёте всех позиций и накладных расходов. Неполный расчёт не мешает дать обоснованную рекомендацию сейчас.'
  ].join('\n');
  return {task,draft,plan,title:r.title,research:true};
}

// Only a user click or drop can request a new run. Reopening a card is idempotent.
async function startTenderResearch(record,{available,read,invoke,started}){
  if(!record.created||record.phase!=='queued')return;
  if(!invoke)throw new Error('Для запуска агента откройте задачу в Zakaz SPB на Mac.');
  const {task,draft,plan}=researchBrief(record);
  if(!task||record.kanzo_warning)throw new Error('Сначала восстановите связь с задачей на доске.');
  const lead=(await available()).find(a=>a.main);
  if(!lead)throw new Error('Отметьте звёздочкой главного агента в разделе «Агенты».');
  const agent=await read(lead);
  const data=await configuredRequest(agent,{task,request:draft,plan},invoke);
  const {thread}=await invoke('start',{...data,researchId:record.id,finishResearch:true,full:false});
  if(!thread)throw new Error('Агент не запущен. Повторите запуск из карточки.');
  return {agent:agent.name,...await started(record,thread)};
}

async function configuredRequest(agent,assignment,invoke){
  let model=agent.model;
  if(!model){
    const status=await invoke('status');
    if(!status.signedIn)throw new Error('Войдите в Codex в настройках агента.');
    model=(status.models.find(m=>m.default)||status.models[0])?.id;
    if(!model)throw new Error('Нет доступной модели. Проверьте настройки агента.');
  }
  return agentRequest({...assignment,agent,model,options:agent.options});
}
