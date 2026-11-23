.class public final Lg2;
.super Ln8;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lg5;


# instance fields
.field public e:Ljava/lang/Object;

.field public f:Ljava/lang/Object;

.field public g:Lr;

.field public h:I

.field public i:I

.field public j:B

.field public synthetic k:Ljava/lang/Object;


# virtual methods
.method public final c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Lw1;

    .line 2
    .line 3
    check-cast p2, Lf1;

    .line 4
    .line 5
    invoke-virtual {p0, p2, p1}, Lg2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    check-cast p0, Lg2;

    .line 10
    .line 11
    sget-object p1, Lc9;->a:Lc9;

    .line 12
    .line 13
    invoke-virtual {p0, p1}, Lg2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method

.method public final e(Lf1;Ljava/lang/Object;)Lf1;
    .registers 3

    .line 1
    new-instance p0, Lg2;

    .line 2
    .line 3
    invoke-direct {p0, p1}, Lg1;-><init>(Lf1;)V

    .line 4
    .line 5
    .line 6
    iput-object p2, p0, Lg2;->k:Ljava/lang/Object;

    .line 7
    .line 8
    return-object p0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 12

    .line 1
    iget-object v0, p0, Lg2;->k:Ljava/lang/Object;

    .line 2
    .line 3
    check-cast v0, Lw1;

    .line 4
    .line 5
    iget-byte v1, p0, Lg2;->j:B

    .line 6
    .line 7
    const/4 v2, 0x3

    .line 8
    const/4 v3, 0x4

    .line 9
    const/4 v4, 0x6

    .line 10
    const/4 v5, 0x0

    .line 11
    const/4 v6, 0x0

    .line 12
    sget-object v7, Lx1;->b:Lx1;

    .line 13
    .line 14
    packed-switch v1, :pswitch_data_0

    .line 15
    .line 16
    .line 17
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 18
    .line 19
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 20
    .line 21
    .line 22
    return-object v6

    .line 23
    :pswitch_0
    iget v0, p0, Lg2;->i:I

    .line 24
    .line 25
    iget v1, p0, Lg2;->h:I

    .line 26
    .line 27
    iget-object v2, p0, Lg2;->g:Lr;

    .line 28
    .line 29
    iget-object v3, p0, Lg2;->f:Ljava/lang/Object;

    .line 30
    .line 31
    check-cast v3, Ljava/lang/String;

    .line 32
    .line 33
    iget-object v5, p0, Lg2;->e:Ljava/lang/Object;

    .line 34
    .line 35
    check-cast v5, Lc0;

    .line 36
    .line 37
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 38
    .line 39
    .line 40
    goto/16 :goto_7

    .line 41
    .line 42
    :pswitch_1
    iget v1, p0, Lg2;->h:I

    .line 43
    .line 44
    iget-object v2, p0, Lg2;->f:Ljava/lang/Object;

    .line 45
    .line 46
    iget-object v8, p0, Lg2;->e:Ljava/lang/Object;

    .line 47
    .line 48
    check-cast v8, Lc0;

    .line 49
    .line 50
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 51
    .line 52
    .line 53
    goto/16 :goto_5

    .line 54
    .line 55
    :pswitch_2
    iget v1, p0, Lg2;->h:I

    .line 56
    .line 57
    iget-object v2, p0, Lg2;->e:Ljava/lang/Object;

    .line 58
    .line 59
    check-cast v2, Lc0;

    .line 60
    .line 61
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 62
    .line 63
    .line 64
    goto/16 :goto_4

    .line 65
    .line 66
    :pswitch_3
    iget v1, p0, Lg2;->h:I

    .line 67
    .line 68
    iget-object v2, p0, Lg2;->e:Ljava/lang/Object;

    .line 69
    .line 70
    check-cast v2, Lc0;

    .line 71
    .line 72
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 73
    .line 74
    .line 75
    goto/16 :goto_3

    .line 76
    .line 77
    :pswitch_4
    iget v1, p0, Lg2;->h:I

    .line 78
    .line 79
    iget-object v8, p0, Lg2;->e:Ljava/lang/Object;

    .line 80
    .line 81
    check-cast v8, Lc0;

    .line 82
    .line 83
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 84
    .line 85
    .line 86
    goto :goto_2

    .line 87
    :pswitch_5
    iget v1, p0, Lg2;->h:I

    .line 88
    .line 89
    iget-object v8, p0, Lg2;->e:Ljava/lang/Object;

    .line 90
    .line 91
    check-cast v8, Lr;

    .line 92
    .line 93
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 94
    .line 95
    .line 96
    goto :goto_1

    .line 97
    :pswitch_6
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 98
    .line 99
    .line 100
    const/4 p1, 0x7

    .line 101
    invoke-static {v5, p1}, Ly7;->a(II)Ls;

    .line 102
    .line 103
    .line 104
    move-result-object p1

    .line 105
    new-instance v1, Lf2;

    .line 106
    .line 107
    invoke-direct {v1, p1, v6}, Lf2;-><init>(Ls;Lf1;)V

    .line 108
    .line 109
    .line 110
    invoke-static {v0, v6, v1, v2}, Lw5;->f(Lw1;Ls1;Lg5;I)Lc8;

    .line 111
    .line 112
    .line 113
    new-instance v1, Lr;

    .line 114
    .line 115
    invoke-direct {v1, p1}, Lr;-><init>(Ls;)V

    .line 116
    .line 117
    .line 118
    move-object v8, v1

    .line 119
    move v1, v5

    .line 120
    :goto_0
    iput-object v0, p0, Lg2;->k:Ljava/lang/Object;

    .line 121
    .line 122
    iput-object v8, p0, Lg2;->e:Ljava/lang/Object;

    .line 123
    .line 124
    iput v1, p0, Lg2;->h:I

    .line 125
    .line 126
    const/4 p1, 0x1

    .line 127
    iput-byte p1, p0, Lg2;->j:B

    .line 128
    .line 129
    invoke-virtual {v8, p0}, Lr;->b(Lg2;)Ljava/lang/Object;

    .line 130
    .line 131
    .line 132
    move-result-object p1

    .line 133
    if-eq p1, v7, :cond_1

    .line 134
    .line 135
    :goto_1
    check-cast p1, Ljava/lang/Boolean;

    .line 136
    .line 137
    invoke-virtual {p1}, Ljava/lang/Boolean;->booleanValue()Z

    .line 138
    .line 139
    .line 140
    move-result p1

    .line 141
    if-eqz p1, :cond_0

    .line 142
    .line 143
    invoke-virtual {v8}, Lr;->c()Ljava/lang/Object;

    .line 144
    .line 145
    .line 146
    move-result-object p1

    .line 147
    check-cast p1, Ljava/lang/Number;

    .line 148
    .line 149
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 150
    .line 151
    .line 152
    move-result p1

    .line 153
    add-int/2addr v1, p1

    .line 154
    goto :goto_0

    .line 155
    :cond_0
    const/4 p1, 0x2

    .line 156
    invoke-static {p1, v4}, Ly7;->a(II)Ls;

    .line 157
    .line 158
    .line 159
    move-result-object v8

    .line 160
    iput-object v0, p0, Lg2;->k:Ljava/lang/Object;

    .line 161
    .line 162
    iput-object v8, p0, Lg2;->e:Ljava/lang/Object;

    .line 163
    .line 164
    iput v1, p0, Lg2;->h:I

    .line 165
    .line 166
    iput-byte p1, p0, Lg2;->j:B

    .line 167
    .line 168
    const-string p1, "x"

    .line 169
    .line 170
    invoke-interface {v8, p1, p0}, Lv7;->q(Ljava/lang/Object;Ln8;)Ljava/lang/Object;

    .line 171
    .line 172
    .line 173
    move-result-object p1

    .line 174
    if-eq p1, v7, :cond_1

    .line 175
    .line 176
    :goto_2
    iput-object v0, p0, Lg2;->k:Ljava/lang/Object;

    .line 177
    .line 178
    iput-object v8, p0, Lg2;->e:Ljava/lang/Object;

    .line 179
    .line 180
    iput v1, p0, Lg2;->h:I

    .line 181
    .line 182
    iput-byte v2, p0, Lg2;->j:B

    .line 183
    .line 184
    const-string p1, "y"

    .line 185
    .line 186
    invoke-interface {v8, p1, p0}, Lv7;->q(Ljava/lang/Object;Ln8;)Ljava/lang/Object;

    .line 187
    .line 188
    .line 189
    move-result-object p1

    .line 190
    if-eq p1, v7, :cond_1

    .line 191
    .line 192
    move-object v2, v8

    .line 193
    :goto_3
    invoke-interface {v2, v6}, Lv7;->h(Ljava/lang/Throwable;)Z

    .line 194
    .line 195
    .line 196
    iput-object v0, p0, Lg2;->k:Ljava/lang/Object;

    .line 197
    .line 198
    iput-object v2, p0, Lg2;->e:Ljava/lang/Object;

    .line 199
    .line 200
    iput v1, p0, Lg2;->h:I

    .line 201
    .line 202
    iput-byte v3, p0, Lg2;->j:B

    .line 203
    .line 204
    invoke-interface {v2, p0}, Lc0;->o(Lg2;)Ljava/lang/Object;

    .line 205
    .line 206
    .line 207
    move-result-object p1

    .line 208
    if-eq p1, v7, :cond_1

    .line 209
    .line 210
    :goto_4
    iput-object v0, p0, Lg2;->k:Ljava/lang/Object;

    .line 211
    .line 212
    iput-object v6, p0, Lg2;->e:Ljava/lang/Object;

    .line 213
    .line 214
    iput-object p1, p0, Lg2;->f:Ljava/lang/Object;

    .line 215
    .line 216
    iput v1, p0, Lg2;->h:I

    .line 217
    .line 218
    const/4 v8, 0x5

    .line 219
    iput-byte v8, p0, Lg2;->j:B

    .line 220
    .line 221
    invoke-interface {v2, p0}, Lc0;->o(Lg2;)Ljava/lang/Object;

    .line 222
    .line 223
    .line 224
    move-result-object v2

    .line 225
    if-eq v2, v7, :cond_1

    .line 226
    .line 227
    move-object v9, v2

    .line 228
    move-object v2, p1

    .line 229
    move-object p1, v9

    .line 230
    :goto_5
    new-instance v8, Ljava/lang/StringBuilder;

    .line 231
    .line 232
    invoke-direct {v8}, Ljava/lang/StringBuilder;-><init>()V

    .line 233
    .line 234
    .line 235
    invoke-virtual {v8, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 236
    .line 237
    .line 238
    invoke-virtual {v8, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 239
    .line 240
    .line 241
    invoke-virtual {v8}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 242
    .line 243
    .line 244
    move-result-object p1

    .line 245
    new-instance v2, Lf2;

    .line 246
    .line 247
    invoke-direct {v2, v6}, Lf2;-><init>(Lf1;)V

    .line 248
    .line 249
    .line 250
    invoke-static {v5, v3}, Ly7;->a(II)Ls;

    .line 251
    .line 252
    .line 253
    move-result-object v3

    .line 254
    sget-object v8, Lt3;->b:Lt3;

    .line 255
    .line 256
    invoke-static {v0, v8}, Lw5;->i(Lw1;Ll1;)Ll1;

    .line 257
    .line 258
    .line 259
    move-result-object v0

    .line 260
    new-instance v8, Le7;

    .line 261
    .line 262
    invoke-direct {v8, v0, v3}, Le7;-><init>(Ll1;Ls;)V

    .line 263
    .line 264
    .line 265
    sget-object v0, Lz1;->b:Lz1;

    .line 266
    .line 267
    invoke-virtual {v8, v0, v8, v2}, Lc;->V(Lz1;Lc;Lg5;)V

    .line 268
    .line 269
    .line 270
    iget-object v0, v8, Le7;->e:Ls;

    .line 271
    .line 272
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 273
    .line 274
    .line 275
    new-instance v2, Lr;

    .line 276
    .line 277
    invoke-direct {v2, v0}, Lr;-><init>(Ls;)V

    .line 278
    .line 279
    .line 280
    move-object v3, p1

    .line 281
    :goto_6
    iput-object v6, p0, Lg2;->k:Ljava/lang/Object;

    .line 282
    .line 283
    iput-object v6, p0, Lg2;->e:Ljava/lang/Object;

    .line 284
    .line 285
    iput-object v3, p0, Lg2;->f:Ljava/lang/Object;

    .line 286
    .line 287
    iput-object v2, p0, Lg2;->g:Lr;

    .line 288
    .line 289
    iput v1, p0, Lg2;->h:I

    .line 290
    .line 291
    iput v5, p0, Lg2;->i:I

    .line 292
    .line 293
    iput-byte v4, p0, Lg2;->j:B

    .line 294
    .line 295
    invoke-virtual {v2, p0}, Lr;->b(Lg2;)Ljava/lang/Object;

    .line 296
    .line 297
    .line 298
    move-result-object p1

    .line 299
    if-ne p1, v7, :cond_2

    .line 300
    .line 301
    :cond_1
    return-object v7

    .line 302
    :cond_2
    move v0, v5

    .line 303
    :goto_7
    check-cast p1, Ljava/lang/Boolean;

    .line 304
    .line 305
    invoke-virtual {p1}, Ljava/lang/Boolean;->booleanValue()Z

    .line 306
    .line 307
    .line 308
    move-result p1

    .line 309
    if-eqz p1, :cond_3

    .line 310
    .line 311
    invoke-virtual {v2}, Lr;->c()Ljava/lang/Object;

    .line 312
    .line 313
    .line 314
    move-result-object p1

    .line 315
    check-cast p1, Ljava/lang/Number;

    .line 316
    .line 317
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 318
    .line 319
    .line 320
    move-result p1

    .line 321
    add-int v5, p1, v0

    .line 322
    .line 323
    goto :goto_6

    .line 324
    :cond_3
    new-instance p0, Ljava/lang/StringBuilder;

    .line 325
    .line 326
    invoke-direct {p0}, Ljava/lang/StringBuilder;-><init>()V

    .line 327
    .line 328
    .line 329
    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 330
    .line 331
    .line 332
    const-string p1, " "

    .line 333
    .line 334
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 335
    .line 336
    .line 337
    invoke-virtual {p0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 338
    .line 339
    .line 340
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 341
    .line 342
    .line 343
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 344
    .line 345
    .line 346
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 347
    .line 348
    .line 349
    move-result-object p0

    .line 350
    return-object p0

    .line 351
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_6
        :pswitch_5
        :pswitch_4
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
