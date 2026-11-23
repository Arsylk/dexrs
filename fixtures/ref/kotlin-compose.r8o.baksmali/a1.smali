.class public final La1;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public final a:Lw3;

.field public final b:Ljava/util/ArrayList;

.field public final c:Ljava/util/ArrayList;

.field public final d:Ljava/util/ArrayList;

.field public final e:Ljava/util/ArrayList;

.field public final f:Ln3;

.field public final g:Ln3;


# direct methods
.method public constructor <init>(Lw3;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, La1;->a:Lw3;

    .line 5
    .line 6
    new-instance p1, Ljava/util/ArrayList;

    .line 7
    .line 8
    invoke-direct {p1}, Ljava/util/ArrayList;-><init>()V

    .line 9
    .line 10
    .line 11
    iput-object p1, p0, La1;->b:Ljava/util/ArrayList;

    .line 12
    .line 13
    new-instance p1, Ljava/util/ArrayList;

    .line 14
    .line 15
    invoke-direct {p1}, Ljava/util/ArrayList;-><init>()V

    .line 16
    .line 17
    .line 18
    iput-object p1, p0, La1;->c:Ljava/util/ArrayList;

    .line 19
    .line 20
    new-instance p1, Ljava/util/ArrayList;

    .line 21
    .line 22
    invoke-direct {p1}, Ljava/util/ArrayList;-><init>()V

    .line 23
    .line 24
    .line 25
    iput-object p1, p0, La1;->d:Ljava/util/ArrayList;

    .line 26
    .line 27
    new-instance p1, Ljava/util/ArrayList;

    .line 28
    .line 29
    invoke-direct {p1}, Ljava/util/ArrayList;-><init>()V

    .line 30
    .line 31
    .line 32
    iput-object p1, p0, La1;->e:Ljava/util/ArrayList;

    .line 33
    .line 34
    new-instance p1, Ln3;

    .line 35
    .line 36
    invoke-direct {p1}, Ln3;-><init>()V

    .line 37
    .line 38
    .line 39
    iput-object p1, p0, La1;->f:Ln3;

    .line 40
    .line 41
    new-instance p1, Ln3;

    .line 42
    .line 43
    invoke-direct {p1}, Ln3;-><init>()V

    .line 44
    .line 45
    .line 46
    iput-object p1, p0, La1;->g:Ln3;

    .line 47
    .line 48
    return-void
.end method


# virtual methods
.method public final a()V
    .registers 2

    .line 1
    iget-object p0, p0, La1;->a:Lw3;

    .line 2
    .line 3
    invoke-virtual {p0}, Lw3;->isEmpty()Z

    .line 4
    .line 5
    .line 6
    move-result v0

    .line 7
    if-nez v0, :cond_1

    .line 8
    .line 9
    const-string v0, "Compose:abandons"

    .line 10
    .line 11
    invoke-static {v0}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V

    .line 12
    .line 13
    .line 14
    :try_start_0
    invoke-virtual {p0}, Lw3;->iterator()Ljava/util/Iterator;

    .line 15
    .line 16
    .line 17
    move-result-object p0

    .line 18
    check-cast p0, Lv3;

    .line 19
    .line 20
    invoke-virtual {p0}, Lv3;->hasNext()Z

    .line 21
    .line 22
    .line 23
    move-result v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 24
    if-nez v0, :cond_0

    .line 25
    .line 26
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 27
    .line 28
    .line 29
    return-void

    .line 30
    :cond_0
    :try_start_1
    invoke-virtual {p0}, Lv3;->next()Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object v0

    .line 34
    invoke-static {v0}, Lw0;->a(Ljava/lang/Object;)V

    .line 35
    .line 36
    .line 37
    invoke-virtual {p0}, Lv3;->remove()V

    .line 38
    .line 39
    .line 40
    const/4 p0, 0x0

    .line 41
    throw p0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 42
    :catchall_0
    move-exception p0

    .line 43
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 44
    .line 45
    .line 46
    throw p0

    .line 47
    :cond_1
    return-void
.end method

.method public final b()V
    .registers 15

    .line 1
    iget-object v0, p0, La1;->e:Ljava/util/ArrayList;

    .line 2
    .line 3
    invoke-virtual {v0}, Ljava/util/ArrayList;->isEmpty()Z

    .line 4
    .line 5
    .line 6
    move-result v1

    .line 7
    iget-object v2, p0, La1;->c:Ljava/util/ArrayList;

    .line 8
    .line 9
    const/4 v3, 0x0

    .line 10
    const/4 v4, 0x0

    .line 11
    if-nez v1, :cond_7

    .line 12
    .line 13
    move-object v5, v3

    .line 14
    move-object v6, v5

    .line 15
    move-object v7, v6

    .line 16
    move v1, v4

    .line 17
    :goto_0
    iget-object v8, p0, La1;->g:Ln3;

    .line 18
    .line 19
    iget v9, v8, Ln3;->b:I

    .line 20
    .line 21
    if-ge v1, v9, :cond_2

    .line 22
    .line 23
    invoke-virtual {v8, v1}, Ln3;->b(I)I

    .line 24
    .line 25
    .line 26
    move-result v9

    .line 27
    const/high16 v10, -0x80000000

    .line 28
    .line 29
    if-gt v10, v9, :cond_1

    .line 30
    .line 31
    invoke-virtual {v0, v1}, Ljava/util/ArrayList;->remove(I)Ljava/lang/Object;

    .line 32
    .line 33
    .line 34
    move-result-object v9

    .line 35
    invoke-virtual {v8, v1}, Ln3;->c(I)I

    .line 36
    .line 37
    .line 38
    move-result v8

    .line 39
    iget-object v10, p0, La1;->f:Ln3;

    .line 40
    .line 41
    invoke-virtual {v10, v1}, Ln3;->c(I)I

    .line 42
    .line 43
    .line 44
    move-result v10

    .line 45
    if-nez v5, :cond_0

    .line 46
    .line 47
    filled-new-array {v9}, [Ljava/lang/Object;

    .line 48
    .line 49
    .line 50
    move-result-object v5

    .line 51
    new-instance v6, Ljava/util/ArrayList;

    .line 52
    .line 53
    new-instance v7, Lg;

    .line 54
    .line 55
    invoke-direct {v7, v5}, Lg;-><init>([Ljava/lang/Object;)V

    .line 56
    .line 57
    .line 58
    invoke-direct {v6, v7}, Ljava/util/ArrayList;-><init>(Ljava/util/Collection;)V

    .line 59
    .line 60
    .line 61
    new-instance v7, Ln3;

    .line 62
    .line 63
    invoke-direct {v7}, Ln3;-><init>()V

    .line 64
    .line 65
    .line 66
    invoke-virtual {v7, v8}, Ln3;->a(I)V

    .line 67
    .line 68
    .line 69
    new-instance v5, Ln3;

    .line 70
    .line 71
    invoke-direct {v5}, Ln3;-><init>()V

    .line 72
    .line 73
    .line 74
    invoke-virtual {v5, v10}, Ln3;->a(I)V

    .line 75
    .line 76
    .line 77
    move-object v13, v6

    .line 78
    move-object v6, v5

    .line 79
    move-object v5, v13

    .line 80
    goto :goto_0

    .line 81
    :cond_0
    invoke-virtual {v6}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 82
    .line 83
    .line 84
    invoke-virtual {v7}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 85
    .line 86
    .line 87
    invoke-interface {v5, v9}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 88
    .line 89
    .line 90
    invoke-virtual {v7, v8}, Ln3;->a(I)V

    .line 91
    .line 92
    .line 93
    invoke-virtual {v6, v10}, Ln3;->a(I)V

    .line 94
    .line 95
    .line 96
    goto :goto_0

    .line 97
    :cond_1
    add-int/lit8 v1, v1, 0x1

    .line 98
    .line 99
    goto :goto_0

    .line 100
    :cond_2
    if-eqz v5, :cond_7

    .line 101
    .line 102
    invoke-virtual {v6}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 103
    .line 104
    .line 105
    invoke-virtual {v7}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 106
    .line 107
    .line 108
    invoke-interface {v5}, Ljava/util/List;->size()I

    .line 109
    .line 110
    .line 111
    move-result v0

    .line 112
    add-int/lit8 v0, v0, -0x1

    .line 113
    .line 114
    move v1, v4

    .line 115
    :goto_1
    if-ge v1, v0, :cond_6

    .line 116
    .line 117
    add-int/lit8 v8, v1, 0x1

    .line 118
    .line 119
    invoke-interface {v5}, Ljava/util/List;->size()I

    .line 120
    .line 121
    .line 122
    move-result v9

    .line 123
    move v10, v8

    .line 124
    :goto_2
    if-ge v10, v9, :cond_5

    .line 125
    .line 126
    invoke-virtual {v7, v1}, Ln3;->b(I)I

    .line 127
    .line 128
    .line 129
    move-result v11

    .line 130
    invoke-virtual {v7, v10}, Ln3;->b(I)I

    .line 131
    .line 132
    .line 133
    move-result v12

    .line 134
    if-lt v11, v12, :cond_3

    .line 135
    .line 136
    if-ne v12, v11, :cond_4

    .line 137
    .line 138
    invoke-virtual {v6, v1}, Ln3;->b(I)I

    .line 139
    .line 140
    .line 141
    move-result v11

    .line 142
    invoke-virtual {v6, v10}, Ln3;->b(I)I

    .line 143
    .line 144
    .line 145
    move-result v12

    .line 146
    if-ge v11, v12, :cond_4

    .line 147
    .line 148
    :cond_3
    invoke-interface {v5, v1}, Ljava/util/List;->get(I)Ljava/lang/Object;

    .line 149
    .line 150
    .line 151
    move-result-object v11

    .line 152
    invoke-interface {v5, v10}, Ljava/util/List;->get(I)Ljava/lang/Object;

    .line 153
    .line 154
    .line 155
    move-result-object v12

    .line 156
    invoke-interface {v5, v1, v12}, Ljava/util/List;->set(ILjava/lang/Object;)Ljava/lang/Object;

    .line 157
    .line 158
    .line 159
    invoke-interface {v5, v10, v11}, Ljava/util/List;->set(ILjava/lang/Object;)Ljava/lang/Object;

    .line 160
    .line 161
    .line 162
    invoke-virtual {v6, v1}, Ln3;->b(I)I

    .line 163
    .line 164
    .line 165
    move-result v11

    .line 166
    invoke-virtual {v6, v10}, Ln3;->b(I)I

    .line 167
    .line 168
    .line 169
    move-result v12

    .line 170
    invoke-virtual {v6, v1, v12}, Ln3;->d(II)V

    .line 171
    .line 172
    .line 173
    invoke-virtual {v6, v10, v11}, Ln3;->d(II)V

    .line 174
    .line 175
    .line 176
    invoke-virtual {v7, v1}, Ln3;->b(I)I

    .line 177
    .line 178
    .line 179
    move-result v11

    .line 180
    invoke-virtual {v7, v10}, Ln3;->b(I)I

    .line 181
    .line 182
    .line 183
    move-result v12

    .line 184
    invoke-virtual {v7, v1, v12}, Ln3;->d(II)V

    .line 185
    .line 186
    .line 187
    invoke-virtual {v7, v10, v11}, Ln3;->d(II)V

    .line 188
    .line 189
    .line 190
    :cond_4
    add-int/lit8 v10, v10, 0x1

    .line 191
    .line 192
    goto :goto_2

    .line 193
    :cond_5
    move v1, v8

    .line 194
    goto :goto_1

    .line 195
    :cond_6
    invoke-virtual {v2, v5}, Ljava/util/ArrayList;->addAll(Ljava/util/Collection;)Z

    .line 196
    .line 197
    .line 198
    :cond_7
    invoke-virtual {v2}, Ljava/util/ArrayList;->isEmpty()Z

    .line 199
    .line 200
    .line 201
    move-result v0

    .line 202
    if-nez v0, :cond_9

    .line 203
    .line 204
    const-string v0, "Compose:onForgotten"

    .line 205
    .line 206
    invoke-static {v0}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V

    .line 207
    .line 208
    .line 209
    :try_start_0
    invoke-virtual {v2}, Ljava/util/ArrayList;->size()I

    .line 210
    .line 211
    .line 212
    move-result v0

    .line 213
    add-int/lit8 v0, v0, -0x1

    .line 214
    .line 215
    :goto_3
    const/4 v1, -0x1

    .line 216
    if-ge v1, v0, :cond_8

    .line 217
    .line 218
    invoke-virtual {v2, v0}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 219
    .line 220
    .line 221
    add-int/lit8 v0, v0, -0x1

    .line 222
    .line 223
    goto :goto_3

    .line 224
    :cond_8
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 225
    .line 226
    .line 227
    goto :goto_4

    .line 228
    :catchall_0
    move-exception p0

    .line 229
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 230
    .line 231
    .line 232
    throw p0

    .line 233
    :cond_9
    :goto_4
    iget-object v0, p0, La1;->b:Ljava/util/ArrayList;

    .line 234
    .line 235
    invoke-virtual {v0}, Ljava/util/ArrayList;->isEmpty()Z

    .line 236
    .line 237
    .line 238
    move-result v1

    .line 239
    if-nez v1, :cond_c

    .line 240
    .line 241
    const-string v1, "Compose:onRemembered"

    .line 242
    .line 243
    invoke-static {v1}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V

    .line 244
    .line 245
    .line 246
    :try_start_1
    invoke-virtual {v0}, Ljava/util/ArrayList;->size()I

    .line 247
    .line 248
    .line 249
    move-result v1
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 250
    if-gtz v1, :cond_a

    .line 251
    .line 252
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 253
    .line 254
    .line 255
    return-void

    .line 256
    :cond_a
    :try_start_2
    invoke-virtual {v0, v4}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 257
    .line 258
    .line 259
    move-result-object v0

    .line 260
    if-nez v0, :cond_b

    .line 261
    .line 262
    iget-object p0, p0, La1;->a:Lw3;

    .line 263
    .line 264
    invoke-virtual {p0, v3}, Lw3;->remove(Ljava/lang/Object;)Z

    .line 265
    .line 266
    .line 267
    throw v3

    .line 268
    :cond_b
    new-instance p0, Ljava/lang/ClassCastException;

    .line 269
    .line 270
    invoke-direct {p0}, Ljava/lang/ClassCastException;-><init>()V

    .line 271
    .line 272
    .line 273
    throw p0
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 274
    :catchall_1
    move-exception p0

    .line 275
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 276
    .line 277
    .line 278
    throw p0

    .line 279
    :cond_c
    return-void
.end method
