import { feature } from '../features.js';
import { addCommands } from '../ribbon.js';
import { S, setTool } from '../tools.js';
import { checkAccess, describePictures, readingOrder, tagDocument } from './forms-access.js';
import { allTips, exportData, importData, mergeForms, repeatPage, requiredFields, resetForm } from './forms-data.js';
import { findFields, kindButtons, startOrder } from './forms-design.js';

const add = (id, title, icon, text, run, group = 'Forms', on = undefined) => feature({ id, group, title, text, icon, run, on });
add('form-fields', 'Form fields', 'formDesign', 'Draw and change text fields, tick boxes, lists, dates, buttons and more.', () => setTool('fields'), 'Forms', () => S.tool === 'fields');
add('form-find', 'Find fields', 'formFind', 'Looks for lines and boxes to fill in, and turns them into fields.', findFields);
add('form-order', 'Tab order', 'formOrder', 'Shows and changes the order in which the Tab key goes through the fields.', startOrder);
add('form-tips', 'Tooltips', 'formTips', 'Says what belongs in each field, all in one table.', allTips);
add('form-required', 'Required fields', 'formRequired', 'Shows which fields still have to be filled in.', requiredFields);
add('form-repeat', 'Repeat page', 'formRepeat', 'Adds copies of a form page with fields of their own.', repeatPage);
add('form-import', 'Import data', 'formImport', 'Fills in the form from an FDF, XFDF, CSV or JSON file.', importData);
add('form-export', 'Export data', 'formExport', 'Saves what is filled in as FDF, XFDF, CSV or JSON.', exportData);
add('form-merge', 'Forms to table', 'formTable', 'Puts many filled copies of a form into one CSV table.', mergeForms);
add('form-reset', 'Reset form', 'formReset', 'Sets all fields back to how they were at the start.', resetForm);
addCommands(kindButtons);

add('access-check', 'Accessibility check', 'access', 'Finds what makes the document hard to read with a screen reader, and fixes some of it.', checkAccess, 'Check');
add('access-pictures', 'Describe pictures', 'accessPicture', 'Goes through the pictures and asks for words that say what they show.', describePictures, 'Check');
add('access-tag', 'Tag document', 'accessTag', 'Marks headings, paragraphs, lists, tables and pictures for screen readers.', tagDocument, 'Check');
add('access-order', 'Reading order', 'accessOrder', 'Shows and changes the order in which a page is read out.', readingOrder, 'Check', () => S.tool === 'reading');
