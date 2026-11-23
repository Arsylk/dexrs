.class public final Lr;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Ld9;


# instance fields
.field public b:Ljava/lang/Object;

.field public c:Lz;

.field public final synthetic d:Ls;


# direct methods
.method public constructor <init>(Ls;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lr;->d:Ls;

    .line 5
    .line 6
    sget-object p1, Lu;->p:Lp2;

    .line 7
    .line 8
    iput-object p1, p0, Lr;->b:Ljava/lang/Object;

    .line 9
    .line 10
    return-void
.end method


# virtual methods
.method public final a(Lf0;I)V
    .registers 3

    .line 1
    iget-object p0, p0, Lr;->c:Lz;

    .line 2
    .line 3
    if-eqz p0, :cond_0

    .line 4
    .line 5
    invoke-virtual {p0, p1, p2}, Lz;->a(Lf0;I)V

    .line 6
    .line 7
    .line 8
    :cond_0
    return-void
.end method

.method public final b(Lg2;)Ljava/lang/Object;
    .registers 14

    .line 1
    iget-object v0, p0, Lr;->b:Ljava/lang/Object;

    .line 2
    .line 3
    sget-object v1, Lu;->p:Lp2;

    .line 4
    .line 5
    const/4 v2, 0x1

    .line 6
    if-eq v0, v1, :cond_0

    .line 7
    .line 8
    sget-object v1, Lu;->l:Lp2;

    .line 9
    .line 10
    if-ne v0, v1, :cond_14

    .line 11
    .line 12
    :cond_0
    sget-object v0, Ls;->g:Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;

    .line 13
    .line 14
    iget-object v3, p0, Lr;->d:Ls;

    .line 15
    .line 16
    invoke-virtual {v0, v3}, Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;->get(Ljava/lang/Object;)Ljava/lang/Object;

    .line 17
    .line 18
    .line 19
    move-result-object v0

    .line 20
    check-cast v0, Lf0;

    .line 21
    .line 22
    :cond_1
    :goto_0
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 23
    .line 24
    sget-wide v4, Ls;->p:J

    .line 25
    .line 26
    invoke-virtual {v1, v3, v4, v5}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 27
    .line 28
    .line 29
    move-result-wide v4

    .line 30
    invoke-virtual {v3, v4, v5, v2}, Ls;->r(JZ)Z

    .line 31
    .line 32
    .line 33
    move-result v1

    .line 34
    if-eqz v1, :cond_3

    .line 35
    .line 36
    sget-object p1, Lu;->l:Lp2;

    .line 37
    .line 38
    iput-object p1, p0, Lr;->b:Ljava/lang/Object;

    .line 39
    .line 40
    invoke-virtual {v3}, Ls;->i()Ljava/lang/Throwable;

    .line 41
    .line 42
    .line 43
    move-result-object p0

    .line 44
    if-nez p0, :cond_2

    .line 45
    .line 46
    const/4 v2, 0x0

    .line 47
    goto/16 :goto_7

    .line 48
    .line 49
    :cond_2
    invoke-static {p0}, Lb8;->b(Ljava/lang/Throwable;)Ljava/lang/Throwable;

    .line 50
    .line 51
    .line 52
    move-result-object p0

    .line 53
    throw p0

    .line 54
    :cond_3
    sget-object v1, Ls;->d:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 55
    .line 56
    invoke-virtual {v1, v3}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndIncrement(Ljava/lang/Object;)J

    .line 57
    .line 58
    .line 59
    move-result-wide v6

    .line 60
    sget v1, Lu;->b:I

    .line 61
    .line 62
    int-to-long v4, v1

    .line 63
    div-long v8, v6, v4

    .line 64
    .line 65
    rem-long v4, v6, v4

    .line 66
    .line 67
    long-to-int v5, v4

    .line 68
    iget-wide v10, v0, Lu7;->d:J

    .line 69
    .line 70
    cmp-long v1, v10, v8

    .line 71
    .line 72
    if-eqz v1, :cond_4

    .line 73
    .line 74
    invoke-virtual {v3, v8, v9, v0}, Ls;->e(JLf0;)Lf0;

    .line 75
    .line 76
    .line 77
    move-result-object v1

    .line 78
    if-eqz v1, :cond_1

    .line 79
    .line 80
    move-object v4, v1

    .line 81
    goto :goto_1

    .line 82
    :cond_4
    move-object v4, v0

    .line 83
    :goto_1
    const/4 v8, 0x0

    .line 84
    invoke-virtual/range {v3 .. v8}, Ls;->B(Lf0;IJLd9;)Ljava/lang/Object;

    .line 85
    .line 86
    .line 87
    move-result-object v0

    .line 88
    sget-object v1, Lu;->m:Lp2;

    .line 89
    .line 90
    const/4 v9, 0x0

    .line 91
    if-eq v0, v1, :cond_15

    .line 92
    .line 93
    sget-object v10, Lu;->o:Lp2;

    .line 94
    .line 95
    if-ne v0, v10, :cond_6

    .line 96
    .line 97
    invoke-virtual {v3}, Ls;->m()J

    .line 98
    .line 99
    .line 100
    move-result-wide v0

    .line 101
    cmp-long v0, v6, v0

    .line 102
    .line 103
    if-gez v0, :cond_5

    .line 104
    .line 105
    invoke-virtual {v4}, Lc1;->b()V

    .line 106
    .line 107
    .line 108
    :cond_5
    move-object v0, v4

    .line 109
    goto :goto_0

    .line 110
    :cond_6
    sget-object v8, Lu;->n:Lp2;

    .line 111
    .line 112
    if-ne v0, v8, :cond_13

    .line 113
    .line 114
    invoke-static {p1}, Ly8;->g(Lf1;)Lf1;

    .line 115
    .line 116
    .line 117
    move-result-object p1

    .line 118
    invoke-static {p1}, Ly8;->d(Lf1;)Lz;

    .line 119
    .line 120
    .line 121
    move-result-object p1

    .line 122
    :try_start_0
    iput-object p1, p0, Lr;->c:Lz;

    .line 123
    .line 124
    move-object v8, p0

    .line 125
    invoke-virtual/range {v3 .. v8}, Ls;->B(Lf0;IJLd9;)Ljava/lang/Object;

    .line 126
    .line 127
    .line 128
    move-result-object p0

    .line 129
    if-ne p0, v1, :cond_7

    .line 130
    .line 131
    invoke-virtual {v8, v4, v5}, Lr;->a(Lf0;I)V

    .line 132
    .line 133
    .line 134
    goto/16 :goto_6

    .line 135
    .line 136
    :cond_7
    if-ne p0, v10, :cond_12

    .line 137
    .line 138
    invoke-virtual {v3}, Ls;->m()J

    .line 139
    .line 140
    .line 141
    move-result-wide v0

    .line 142
    cmp-long p0, v6, v0

    .line 143
    .line 144
    if-gez p0, :cond_8

    .line 145
    .line 146
    invoke-virtual {v4}, Lc1;->b()V

    .line 147
    .line 148
    .line 149
    :cond_8
    sget-object p0, Ls;->g:Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;

    .line 150
    .line 151
    invoke-virtual {p0, v3}, Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;->get(Ljava/lang/Object;)Ljava/lang/Object;

    .line 152
    .line 153
    .line 154
    move-result-object p0

    .line 155
    check-cast p0, Lf0;

    .line 156
    .line 157
    :cond_9
    :goto_2
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 158
    .line 159
    sget-wide v4, Ls;->p:J

    .line 160
    .line 161
    invoke-virtual {v0, v3, v4, v5}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 162
    .line 163
    .line 164
    move-result-wide v0

    .line 165
    invoke-virtual {v3, v0, v1, v2}, Ls;->r(JZ)Z

    .line 166
    .line 167
    .line 168
    move-result v0

    .line 169
    if-eqz v0, :cond_c

    .line 170
    .line 171
    iget-object p0, v8, Lr;->c:Lz;

    .line 172
    .line 173
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 174
    .line 175
    .line 176
    iput-object v9, v8, Lr;->c:Lz;

    .line 177
    .line 178
    sget-object v0, Lu;->l:Lp2;

    .line 179
    .line 180
    iput-object v0, v8, Lr;->b:Ljava/lang/Object;

    .line 181
    .line 182
    invoke-virtual {v3}, Ls;->i()Ljava/lang/Throwable;

    .line 183
    .line 184
    .line 185
    move-result-object v0

    .line 186
    if-nez v0, :cond_a

    .line 187
    .line 188
    sget-object v0, Ljava/lang/Boolean;->FALSE:Ljava/lang/Boolean;

    .line 189
    .line 190
    invoke-virtual {p0, v0}, Lz;->j(Ljava/lang/Object;)V

    .line 191
    .line 192
    .line 193
    goto/16 :goto_6

    .line 194
    .line 195
    :cond_a
    sget-boolean v1, La3;->b:Z

    .line 196
    .line 197
    if-eqz v1, :cond_b

    .line 198
    .line 199
    invoke-static {v0, p0}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 200
    .line 201
    .line 202
    move-result-object v0

    .line 203
    :cond_b
    new-instance v1, Ll7;

    .line 204
    .line 205
    invoke-direct {v1, v0}, Ll7;-><init>(Ljava/lang/Throwable;)V

    .line 206
    .line 207
    .line 208
    invoke-virtual {p0, v1}, Lz;->j(Ljava/lang/Object;)V

    .line 209
    .line 210
    .line 211
    goto :goto_6

    .line 212
    :cond_c
    sget-object v0, Ls;->d:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 213
    .line 214
    invoke-virtual {v0, v3}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndIncrement(Ljava/lang/Object;)J

    .line 215
    .line 216
    .line 217
    move-result-wide v6

    .line 218
    sget v0, Lu;->b:I

    .line 219
    .line 220
    int-to-long v0, v0

    .line 221
    div-long v4, v6, v0

    .line 222
    .line 223
    rem-long v0, v6, v0

    .line 224
    .line 225
    long-to-int v0, v0

    .line 226
    iget-wide v10, p0, Lu7;->d:J

    .line 227
    .line 228
    cmp-long v1, v10, v4

    .line 229
    .line 230
    if-eqz v1, :cond_d

    .line 231
    .line 232
    invoke-virtual {v3, v4, v5, p0}, Ls;->e(JLf0;)Lf0;

    .line 233
    .line 234
    .line 235
    move-result-object v1

    .line 236
    if-eqz v1, :cond_9

    .line 237
    .line 238
    move-object v4, v1

    .line 239
    :goto_3
    move v5, v0

    .line 240
    goto :goto_4

    .line 241
    :cond_d
    move-object v4, p0

    .line 242
    goto :goto_3

    .line 243
    :goto_4
    invoke-virtual/range {v3 .. v8}, Ls;->B(Lf0;IJLd9;)Ljava/lang/Object;

    .line 244
    .line 245
    .line 246
    move-result-object p0

    .line 247
    move-object v1, v4

    .line 248
    sget-object v0, Lu;->m:Lp2;

    .line 249
    .line 250
    if-ne p0, v0, :cond_e

    .line 251
    .line 252
    invoke-virtual {v8, v1, v5}, Lr;->a(Lf0;I)V

    .line 253
    .line 254
    .line 255
    goto :goto_6

    .line 256
    :cond_e
    sget-object v0, Lu;->o:Lp2;

    .line 257
    .line 258
    if-ne p0, v0, :cond_10

    .line 259
    .line 260
    invoke-virtual {v3}, Ls;->m()J

    .line 261
    .line 262
    .line 263
    move-result-wide v4

    .line 264
    cmp-long p0, v6, v4

    .line 265
    .line 266
    if-gez p0, :cond_f

    .line 267
    .line 268
    invoke-virtual {v1}, Lc1;->b()V

    .line 269
    .line 270
    .line 271
    :cond_f
    move-object p0, v1

    .line 272
    goto :goto_2

    .line 273
    :cond_10
    sget-object v0, Lu;->n:Lp2;

    .line 274
    .line 275
    if-eq p0, v0, :cond_11

    .line 276
    .line 277
    invoke-virtual {v1}, Lc1;->b()V

    .line 278
    .line 279
    .line 280
    goto :goto_5

    .line 281
    :cond_11
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 282
    .line 283
    const-string v0, "unexpected"

    .line 284
    .line 285
    invoke-direct {p0, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 286
    .line 287
    .line 288
    throw p0

    .line 289
    :cond_12
    invoke-virtual {v4}, Lc1;->b()V

    .line 290
    .line 291
    .line 292
    :goto_5
    iput-object p0, v8, Lr;->b:Ljava/lang/Object;

    .line 293
    .line 294
    iput-object v9, v8, Lr;->c:Lz;

    .line 295
    .line 296
    sget-object p0, Ljava/lang/Boolean;->TRUE:Ljava/lang/Boolean;

    .line 297
    .line 298
    iget v0, p1, Lm3;->c:I

    .line 299
    .line 300
    invoke-virtual {p1, p0, v0, v9}, Lz;->A(Ljava/lang/Object;ILq7;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 301
    .line 302
    .line 303
    :goto_6
    invoke-virtual {p1}, Lz;->s()Ljava/lang/Object;

    .line 304
    .line 305
    .line 306
    move-result-object p0

    .line 307
    return-object p0

    .line 308
    :catchall_0
    move-exception v0

    .line 309
    move-object p0, v0

    .line 310
    invoke-virtual {p1}, Lz;->z()V

    .line 311
    .line 312
    .line 313
    throw p0

    .line 314
    :cond_13
    move-object v8, p0

    .line 315
    invoke-virtual {v4}, Lc1;->b()V

    .line 316
    .line 317
    .line 318
    iput-object v0, v8, Lr;->b:Ljava/lang/Object;

    .line 319
    .line 320
    :cond_14
    :goto_7
    invoke-static {v2}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    .line 321
    .line 322
    .line 323
    move-result-object p0

    .line 324
    return-object p0

    .line 325
    :cond_15
    const-string p0, "unreachable"

    .line 326
    .line 327
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 328
    .line 329
    .line 330
    return-object v9
.end method

.method public final c()Ljava/lang/Object;
    .registers 3

    .line 1
    iget-object v0, p0, Lr;->b:Ljava/lang/Object;

    .line 2
    .line 3
    sget-object v1, Lu;->p:Lp2;

    .line 4
    .line 5
    if-eq v0, v1, :cond_1

    .line 6
    .line 7
    iput-object v1, p0, Lr;->b:Ljava/lang/Object;

    .line 8
    .line 9
    sget-object v1, Lu;->l:Lp2;

    .line 10
    .line 11
    if-eq v0, v1, :cond_0

    .line 12
    .line 13
    return-object v0

    .line 14
    :cond_0
    iget-object p0, p0, Lr;->d:Ls;

    .line 15
    .line 16
    invoke-virtual {p0}, Ls;->j()Ljava/lang/Throwable;

    .line 17
    .line 18
    .line 19
    move-result-object p0

    .line 20
    invoke-static {p0}, Lb8;->b(Ljava/lang/Throwable;)Ljava/lang/Throwable;

    .line 21
    .line 22
    .line 23
    move-result-object p0

    .line 24
    throw p0

    .line 25
    :cond_1
    const-string p0, "`hasNext()` has not been invoked"

    .line 26
    .line 27
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 28
    .line 29
    .line 30
    const/4 p0, 0x0

    .line 31
    return-object p0
.end method
