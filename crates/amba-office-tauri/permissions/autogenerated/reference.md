## Default Permission

Everything the editors ask for: reading, writing and undoing the files that are open, and the system's
dialogs to open and save. The page names a file by an id. It can open one by its path only where the app
allows it in Rust (`Builder::allow_folder`, `Builder::allow`).

#### This default permission set includes the following:

- `allow-add-chart`
- `allow-accept-numbers`
- `allow-calculate`
- `allow-cell-allows`
- `allow-cell-format`
- `allow-cell-rule`
- `allow-change-lines`
- `allow-change-object`
- `allow-change-sheets`
- `allow-change-table`
- `allow-charts`
- `allow-check-numbers`
- `allow-clear`
- `allow-close`
- `allow-cond-formats`
- `allow-convert-text`
- `allow-copy-as-newer`
- `allow-copy-as-ods`
- `allow-copy-as-xlsx`
- `allow-create-pivot`
- `allow-deck-chart`
- `allow-deck-edit`
- `allow-deck-export-pdf`
- `allow-deck-format`
- `allow-deck-insert-picture`
- `allow-deck-layout`
- `allow-deck-layouts`
- `allow-deck-slide`
- `allow-deck-table`
- `allow-default-size`
- `allow-edit-cells`
- `allow-edit-chart`
- `allow-edit-cond-formats`
- `allow-edit-name`
- `allow-edit-note`
- `allow-edit-pivot`
- `allow-export-pdf`
- `allow-fill`
- `allow-fill-preview`
- `allow-filter`
- `allow-filter-values`
- `allow-filters`
- `allow-find`
- `allow-find-cancel`
- `allow-font`
- `allow-font-faces`
- `allow-format`
- `allow-freeze`
- `allow-has-password`
- `allow-hide-lines`
- `allow-layout`
- `allow-licences`
- `allow-locale`
- `allow-names`
- `allow-new-deck`
- `allow-new-file`
- `allow-notes`
- `allow-number-preview`
- `allow-number-text`
- `allow-open-dialog`
- `allow-open-link`
- `allow-open-path`
- `allow-page-setup`
- `allow-paste`
- `allow-pick-picture`
- `allow-pivot-fields`
- `allow-pivots`
- `allow-print-layout`
- `allow-print-page`
- `allow-put-cells`
- `allow-read-text-as`
- `allow-refresh-pivot`
- `allow-region`
- `allow-repaired`
- `allow-replace`
- `allow-replace-find`
- `allow-resize`
- `allow-save-copy`
- `allow-set-validation`
- `allow-sheet-delete-preview`
- `allow-shift-cells`
- `allow-sort`
- `allow-sort-colors`
- `allow-sort-plan`
- `allow-spills`
- `allow-stats`
- `allow-tabs`
- `allow-text-format`
- `allow-tidy`
- `allow-tidy-info`
- `allow-tile`
- `allow-undo`
- `allow-unlock`
- `allow-unlock-cancel`
- `allow-validation-list`
- `allow-validation-list-accepts`
- `allow-word-check-paragraph`
- `allow-word-check-range`
- `allow-word-edit`
- `allow-word-export-pdf`
- `allow-word-format`
- `allow-word-hit`
- `allow-word-insert-picture`
- `allow-word-layout`
- `allow-word-layout-update`
- `allow-word-page`
- `allow-word-page-setup`
- `allow-word-step`
- `allow-word-typed-lines`

## Permission Table

<table>
<tr>
<th>Identifier</th>
<th>Description</th>
</tr>


<tr>
<td>

`amba-office-tauri:allow-accept-numbers`

</td>
<td>

Enables the accept_numbers command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-accept-numbers`

</td>
<td>

Denies the accept_numbers command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-add-chart`

</td>
<td>

Enables the add_chart command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-add-chart`

</td>
<td>

Denies the add_chart command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-calculate`

</td>
<td>

Enables the calculate command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-calculate`

</td>
<td>

Denies the calculate command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-cell-allows`

</td>
<td>

Enables the cell_allows command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-cell-allows`

</td>
<td>

Denies the cell_allows command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-cell-format`

</td>
<td>

Enables the cell_format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-cell-format`

</td>
<td>

Denies the cell_format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-cell-rule`

</td>
<td>

Enables the cell_rule command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-cell-rule`

</td>
<td>

Denies the cell_rule command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-change-lines`

</td>
<td>

Enables the change_lines command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-change-lines`

</td>
<td>

Denies the change_lines command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-change-object`

</td>
<td>

Enables the change_object command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-change-object`

</td>
<td>

Denies the change_object command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-change-sheets`

</td>
<td>

Enables the change_sheets command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-change-sheets`

</td>
<td>

Denies the change_sheets command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-change-table`

</td>
<td>

Enables the change_table command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-change-table`

</td>
<td>

Denies the change_table command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-charts`

</td>
<td>

Enables the charts command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-charts`

</td>
<td>

Denies the charts command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-check-numbers`

</td>
<td>

Enables the check_numbers command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-check-numbers`

</td>
<td>

Denies the check_numbers command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-clear`

</td>
<td>

Enables the clear command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-clear`

</td>
<td>

Denies the clear command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-close`

</td>
<td>

Enables the close command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-close`

</td>
<td>

Denies the close command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-cond-formats`

</td>
<td>

Enables the cond_formats command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-cond-formats`

</td>
<td>

Denies the cond_formats command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-convert-text`

</td>
<td>

Enables the convert_text command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-convert-text`

</td>
<td>

Denies the convert_text command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-copy-as-newer`

</td>
<td>

Enables the copy_as_newer command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-copy-as-newer`

</td>
<td>

Denies the copy_as_newer command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-copy-as-ods`

</td>
<td>

Enables the copy_as_ods command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-copy-as-ods`

</td>
<td>

Denies the copy_as_ods command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-copy-as-xlsx`

</td>
<td>

Enables the copy_as_xlsx command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-copy-as-xlsx`

</td>
<td>

Denies the copy_as_xlsx command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-create-pivot`

</td>
<td>

Enables the create_pivot command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-create-pivot`

</td>
<td>

Denies the create_pivot command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-deck-chart`

</td>
<td>

Enables the deck_chart command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-deck-chart`

</td>
<td>

Denies the deck_chart command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-deck-edit`

</td>
<td>

Enables the deck_edit command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-deck-edit`

</td>
<td>

Denies the deck_edit command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-deck-export-pdf`

</td>
<td>

Enables the deck_export_pdf command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-deck-export-pdf`

</td>
<td>

Denies the deck_export_pdf command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-deck-format`

</td>
<td>

Enables the deck_format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-deck-format`

</td>
<td>

Denies the deck_format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-deck-insert-picture`

</td>
<td>

Enables the deck_insert_picture command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-deck-insert-picture`

</td>
<td>

Denies the deck_insert_picture command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-deck-layout`

</td>
<td>

Enables the deck_layout command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-deck-layout`

</td>
<td>

Denies the deck_layout command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-deck-layouts`

</td>
<td>

Enables the deck_layouts command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-deck-layouts`

</td>
<td>

Denies the deck_layouts command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-deck-slide`

</td>
<td>

Enables the deck_slide command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-deck-slide`

</td>
<td>

Denies the deck_slide command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-deck-table`

</td>
<td>

Enables the deck_table command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-deck-table`

</td>
<td>

Denies the deck_table command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-default-size`

</td>
<td>

Enables the default_size command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-default-size`

</td>
<td>

Denies the default_size command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-edit-cells`

</td>
<td>

Enables the edit_cells command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-edit-cells`

</td>
<td>

Denies the edit_cells command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-edit-chart`

</td>
<td>

Enables the edit_chart command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-edit-chart`

</td>
<td>

Denies the edit_chart command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-edit-cond-formats`

</td>
<td>

Enables the edit_cond_formats command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-edit-cond-formats`

</td>
<td>

Denies the edit_cond_formats command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-edit-name`

</td>
<td>

Enables the edit_name command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-edit-name`

</td>
<td>

Denies the edit_name command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-edit-note`

</td>
<td>

Enables the edit_note command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-edit-note`

</td>
<td>

Denies the edit_note command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-edit-pivot`

</td>
<td>

Enables the edit_pivot command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-edit-pivot`

</td>
<td>

Denies the edit_pivot command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-export-pdf`

</td>
<td>

Enables the export_pdf command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-export-pdf`

</td>
<td>

Denies the export_pdf command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-fill`

</td>
<td>

Enables the fill command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-fill`

</td>
<td>

Denies the fill command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-fill-preview`

</td>
<td>

Enables the fill_preview command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-fill-preview`

</td>
<td>

Denies the fill_preview command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-filter`

</td>
<td>

Enables the filter command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-filter`

</td>
<td>

Denies the filter command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-filter-values`

</td>
<td>

Enables the filter_values command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-filter-values`

</td>
<td>

Denies the filter_values command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-filters`

</td>
<td>

Enables the filters command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-filters`

</td>
<td>

Denies the filters command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-find`

</td>
<td>

Enables the find command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-find`

</td>
<td>

Denies the find command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-find-cancel`

</td>
<td>

Enables the find_cancel command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-find-cancel`

</td>
<td>

Denies the find_cancel command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-font`

</td>
<td>

Enables the font command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-font`

</td>
<td>

Denies the font command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-font-faces`

</td>
<td>

Enables the font_faces command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-font-faces`

</td>
<td>

Denies the font_faces command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-format`

</td>
<td>

Enables the format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-format`

</td>
<td>

Denies the format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-freeze`

</td>
<td>

Enables the freeze command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-freeze`

</td>
<td>

Denies the freeze command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-has-password`

</td>
<td>

Enables the has_password command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-has-password`

</td>
<td>

Denies the has_password command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-hide-lines`

</td>
<td>

Enables the hide_lines command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-hide-lines`

</td>
<td>

Denies the hide_lines command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-layout`

</td>
<td>

Enables the layout command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-layout`

</td>
<td>

Denies the layout command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-licences`

</td>
<td>

Enables the licences command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-licences`

</td>
<td>

Denies the licences command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-locale`

</td>
<td>

Enables the locale command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-locale`

</td>
<td>

Denies the locale command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-names`

</td>
<td>

Enables the names command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-names`

</td>
<td>

Denies the names command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-new-deck`

</td>
<td>

Enables the new_deck command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-new-deck`

</td>
<td>

Denies the new_deck command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-new-file`

</td>
<td>

Enables the new_file command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-new-file`

</td>
<td>

Denies the new_file command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-notes`

</td>
<td>

Enables the notes command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-notes`

</td>
<td>

Denies the notes command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-number-preview`

</td>
<td>

Enables the number_preview command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-number-preview`

</td>
<td>

Denies the number_preview command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-number-text`

</td>
<td>

Enables the number_text command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-number-text`

</td>
<td>

Denies the number_text command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-open-dialog`

</td>
<td>

Enables the open_dialog command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-open-dialog`

</td>
<td>

Denies the open_dialog command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-open-link`

</td>
<td>

Enables the open_link command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-open-link`

</td>
<td>

Denies the open_link command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-open-path`

</td>
<td>

Enables the open_path command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-open-path`

</td>
<td>

Denies the open_path command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-page-setup`

</td>
<td>

Enables the page_setup command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-page-setup`

</td>
<td>

Denies the page_setup command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-paste`

</td>
<td>

Enables the paste command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-paste`

</td>
<td>

Denies the paste command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-pick-picture`

</td>
<td>

Enables the pick_picture command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-pick-picture`

</td>
<td>

Denies the pick_picture command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-pivot-fields`

</td>
<td>

Enables the pivot_fields command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-pivot-fields`

</td>
<td>

Denies the pivot_fields command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-pivots`

</td>
<td>

Enables the pivots command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-pivots`

</td>
<td>

Denies the pivots command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-print-layout`

</td>
<td>

Enables the print_layout command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-print-layout`

</td>
<td>

Denies the print_layout command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-print-page`

</td>
<td>

Enables the print_page command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-print-page`

</td>
<td>

Denies the print_page command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-put-cells`

</td>
<td>

Enables the put_cells command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-put-cells`

</td>
<td>

Denies the put_cells command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-read-text-as`

</td>
<td>

Enables the read_text_as command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-read-text-as`

</td>
<td>

Denies the read_text_as command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-refresh-pivot`

</td>
<td>

Enables the refresh_pivot command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-refresh-pivot`

</td>
<td>

Denies the refresh_pivot command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-region`

</td>
<td>

Enables the region command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-region`

</td>
<td>

Denies the region command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-repaired`

</td>
<td>

Enables the repaired command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-repaired`

</td>
<td>

Denies the repaired command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-replace`

</td>
<td>

Enables the replace command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-replace`

</td>
<td>

Denies the replace command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-replace-find`

</td>
<td>

Enables the replace_find command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-replace-find`

</td>
<td>

Denies the replace_find command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-resize`

</td>
<td>

Enables the resize command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-resize`

</td>
<td>

Denies the resize command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-save-copy`

</td>
<td>

Enables the save_copy command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-save-copy`

</td>
<td>

Denies the save_copy command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-set-validation`

</td>
<td>

Enables the set_validation command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-set-validation`

</td>
<td>

Denies the set_validation command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-sheet-delete-preview`

</td>
<td>

Enables the sheet_delete_preview command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-sheet-delete-preview`

</td>
<td>

Denies the sheet_delete_preview command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-shift-cells`

</td>
<td>

Enables the shift_cells command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-shift-cells`

</td>
<td>

Denies the shift_cells command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-sort`

</td>
<td>

Enables the sort command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-sort`

</td>
<td>

Denies the sort command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-sort-colors`

</td>
<td>

Enables the sort_colors command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-sort-colors`

</td>
<td>

Denies the sort_colors command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-sort-plan`

</td>
<td>

Enables the sort_plan command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-sort-plan`

</td>
<td>

Denies the sort_plan command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-spills`

</td>
<td>

Enables the spills command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-spills`

</td>
<td>

Denies the spills command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-stats`

</td>
<td>

Enables the stats command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-stats`

</td>
<td>

Denies the stats command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-tabs`

</td>
<td>

Enables the tabs command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-tabs`

</td>
<td>

Denies the tabs command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-text-format`

</td>
<td>

Enables the text_format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-text-format`

</td>
<td>

Denies the text_format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-tidy`

</td>
<td>

Enables the tidy command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-tidy`

</td>
<td>

Denies the tidy command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-tidy-info`

</td>
<td>

Enables the tidy_info command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-tidy-info`

</td>
<td>

Denies the tidy_info command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-tile`

</td>
<td>

Enables the tile command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-tile`

</td>
<td>

Denies the tile command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-undo`

</td>
<td>

Enables the undo command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-undo`

</td>
<td>

Denies the undo command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-unlock`

</td>
<td>

Enables the unlock command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-unlock`

</td>
<td>

Denies the unlock command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-unlock-cancel`

</td>
<td>

Enables the unlock_cancel command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-unlock-cancel`

</td>
<td>

Denies the unlock_cancel command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-validation-list`

</td>
<td>

Enables the validation_list command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-validation-list`

</td>
<td>

Denies the validation_list command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-validation-list-accepts`

</td>
<td>

Enables the validation_list_accepts command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-validation-list-accepts`

</td>
<td>

Denies the validation_list_accepts command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-check-paragraph`

</td>
<td>

Enables the word_check_paragraph command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-check-paragraph`

</td>
<td>

Denies the word_check_paragraph command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-check-range`

</td>
<td>

Enables the word_check_range command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-check-range`

</td>
<td>

Denies the word_check_range command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-edit`

</td>
<td>

Enables the word_edit command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-edit`

</td>
<td>

Denies the word_edit command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-export-pdf`

</td>
<td>

Enables the word_export_pdf command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-export-pdf`

</td>
<td>

Denies the word_export_pdf command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-format`

</td>
<td>

Enables the word_format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-format`

</td>
<td>

Denies the word_format command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-hit`

</td>
<td>

Enables the word_hit command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-hit`

</td>
<td>

Denies the word_hit command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-insert-picture`

</td>
<td>

Enables the word_insert_picture command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-insert-picture`

</td>
<td>

Denies the word_insert_picture command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-layout`

</td>
<td>

Enables the word_layout command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-layout`

</td>
<td>

Denies the word_layout command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-layout-update`

</td>
<td>

Enables the word_layout_update command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-layout-update`

</td>
<td>

Denies the word_layout_update command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-page`

</td>
<td>

Enables the word_page command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-page`

</td>
<td>

Denies the word_page command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-page-setup`

</td>
<td>

Enables the word_page_setup command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-page-setup`

</td>
<td>

Denies the word_page_setup command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-step`

</td>
<td>

Enables the word_step command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-step`

</td>
<td>

Denies the word_step command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:allow-word-typed-lines`

</td>
<td>

Enables the word_typed_lines command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`amba-office-tauri:deny-word-typed-lines`

</td>
<td>

Denies the word_typed_lines command without any pre-configured scope.

</td>
</tr>
</table>
