.class public final Lx3;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public a:[J

.field public b:[Ljava/lang/Object;

.field public c:I

.field public d:I

.field public e:I


# direct methods
.method public constructor <init>()V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    sget-object v0, Ly5;->a:[J

    .line 5
    .line 6
    iput-object v0, p0, Lx3;->a:[J

    .line 7
    .line 8
    sget-object v0, Lm7;->a:[Ljava/lang/Object;

    .line 9
    .line 10
    iput-object v0, p0, Lx3;->b:[Ljava/lang/Object;

    .line 11
    .line 12
    const/4 v0, 0x6

    .line 13
    invoke-static {v0}, Ly5;->f(I)I

    .line 14
    .line 15
    .line 16
    move-result v0

    .line 17
    invoke-virtual {p0, v0}, Lx3;->f(I)V

    .line 18
    .line 19
    .line 20
    return-void
.end method


# virtual methods
.method public final a(Ljava/lang/Object;)Z
    .registers 5

    .line 1
    iget v0, p0, Lx3;->d:I

    .line 2
    .line 3
    invoke-virtual {p0, p1}, Lx3;->d(Ljava/lang/Object;)I

    .line 4
    .line 5
    .line 6
    move-result v1

    .line 7
    iget-object v2, p0, Lx3;->b:[Ljava/lang/Object;

    .line 8
    .line 9
    aput-object p1, v2, v1

    .line 10
    .line 11
    iget p0, p0, Lx3;->d:I

    .line 12
    .line 13
    if-eq p0, v0, :cond_0

    .line 14
    .line 15
    const/4 p0, 0x1

    .line 16
    return p0

    .line 17
    :cond_0
    const/4 p0, 0x0

    .line 18
    return p0
.end method

.method public final b()V
    .registers 11

    .line 1
    const/4 v0, 0x0

    .line 2
    iput v0, p0, Lx3;->d:I

    .line 3
    .line 4
    iget-object v1, p0, Lx3;->a:[J

    .line 5
    .line 6
    sget-object v2, Ly5;->a:[J

    .line 7
    .line 8
    if-eq v1, v2, :cond_0

    .line 9
    .line 10
    invoke-static {v1}, Li;->r([J)V

    .line 11
    .line 12
    .line 13
    iget-object v1, p0, Lx3;->a:[J

    .line 14
    .line 15
    iget v2, p0, Lx3;->c:I

    .line 16
    .line 17
    shr-int/lit8 v3, v2, 0x3

    .line 18
    .line 19
    and-int/lit8 v2, v2, 0x7

    .line 20
    .line 21
    shl-int/lit8 v2, v2, 0x3

    .line 22
    .line 23
    aget-wide v4, v1, v3

    .line 24
    .line 25
    const-wide/16 v6, 0xff

    .line 26
    .line 27
    shl-long/2addr v6, v2

    .line 28
    not-long v8, v6

    .line 29
    and-long/2addr v4, v8

    .line 30
    or-long/2addr v4, v6

    .line 31
    aput-wide v4, v1, v3

    .line 32
    .line 33
    :cond_0
    iget-object v1, p0, Lx3;->b:[Ljava/lang/Object;

    .line 34
    .line 35
    iget v2, p0, Lx3;->c:I

    .line 36
    .line 37
    invoke-static {v1, v0, v2}, Li;->q([Ljava/lang/Object;II)V

    .line 38
    .line 39
    .line 40
    iget v0, p0, Lx3;->c:I

    .line 41
    .line 42
    invoke-static {v0}, Ly5;->c(I)I

    .line 43
    .line 44
    .line 45
    move-result v0

    .line 46
    iget v1, p0, Lx3;->d:I

    .line 47
    .line 48
    sub-int/2addr v0, v1

    .line 49
    iput v0, p0, Lx3;->e:I

    .line 50
    .line 51
    return-void
.end method

.method public final c(Ljava/lang/Object;)Z
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    if-eqz v1, :cond_0

    .line 7
    .line 8
    invoke-virtual {v1}, Ljava/lang/Object;->hashCode()I

    .line 9
    .line 10
    .line 11
    move-result v3

    .line 12
    goto :goto_0

    .line 13
    :cond_0
    move v3, v2

    .line 14
    :goto_0
    const v4, -0x3361d2af    # -8.293031E7f

    .line 15
    .line 16
    .line 17
    mul-int/2addr v3, v4

    .line 18
    shl-int/lit8 v4, v3, 0x10

    .line 19
    .line 20
    xor-int/2addr v3, v4

    .line 21
    and-int/lit8 v4, v3, 0x7f

    .line 22
    .line 23
    iget v5, v0, Lx3;->c:I

    .line 24
    .line 25
    ushr-int/lit8 v3, v3, 0x7

    .line 26
    .line 27
    and-int/2addr v3, v5

    .line 28
    move v6, v2

    .line 29
    :goto_1
    iget-object v7, v0, Lx3;->a:[J

    .line 30
    .line 31
    shr-int/lit8 v8, v3, 0x3

    .line 32
    .line 33
    and-int/lit8 v9, v3, 0x7

    .line 34
    .line 35
    shl-int/lit8 v9, v9, 0x3

    .line 36
    .line 37
    aget-wide v10, v7, v8

    .line 38
    .line 39
    ushr-long/2addr v10, v9

    .line 40
    const/4 v12, 0x1

    .line 41
    add-int/2addr v8, v12

    .line 42
    aget-wide v13, v7, v8

    .line 43
    .line 44
    rsub-int/lit8 v7, v9, 0x40

    .line 45
    .line 46
    shl-long/2addr v13, v7

    .line 47
    int-to-long v7, v9

    .line 48
    neg-long v7, v7

    .line 49
    const/16 v9, 0x3f

    .line 50
    .line 51
    shr-long/2addr v7, v9

    .line 52
    and-long/2addr v13, v7

    .line 53
    or-long/2addr v10, v13

    .line 54
    int-to-long v7, v4

    .line 55
    const-wide v13, 0x101010101010101L

    .line 56
    .line 57
    .line 58
    .line 59
    .line 60
    mul-long/2addr v7, v13

    .line 61
    xor-long/2addr v7, v10

    .line 62
    sub-long v13, v7, v13

    .line 63
    .line 64
    not-long v7, v7

    .line 65
    and-long/2addr v13, v7

    .line 66
    const-wide v7, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 67
    .line 68
    .line 69
    .line 70
    .line 71
    and-long/2addr v13, v7

    .line 72
    :goto_2
    const-wide/16 v15, 0x0

    .line 73
    .line 74
    cmp-long v9, v13, v15

    .line 75
    .line 76
    if-eqz v9, :cond_1

    .line 77
    .line 78
    invoke-static {v13, v14}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 79
    .line 80
    .line 81
    move-result v9

    .line 82
    shr-int/lit8 v9, v9, 0x3

    .line 83
    .line 84
    add-int/2addr v9, v3

    .line 85
    and-int/2addr v9, v5

    .line 86
    iget-object v15, v0, Lx3;->b:[Ljava/lang/Object;

    .line 87
    .line 88
    aget-object v15, v15, v9

    .line 89
    .line 90
    invoke-static {v15, v1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 91
    .line 92
    .line 93
    move-result v15

    .line 94
    if-nez v15, :cond_2

    .line 95
    .line 96
    const-wide/16 v15, 0x1

    .line 97
    .line 98
    sub-long v15, v13, v15

    .line 99
    .line 100
    and-long/2addr v13, v15

    .line 101
    goto :goto_2

    .line 102
    :cond_1
    not-long v13, v10

    .line 103
    const/4 v9, 0x6

    .line 104
    shl-long/2addr v13, v9

    .line 105
    and-long/2addr v10, v13

    .line 106
    and-long/2addr v10, v7

    .line 107
    cmp-long v7, v10, v15

    .line 108
    .line 109
    if-eqz v7, :cond_4

    .line 110
    .line 111
    const/4 v9, -0x1

    .line 112
    :cond_2
    if-ltz v9, :cond_3

    .line 113
    .line 114
    return v12

    .line 115
    :cond_3
    return v2

    .line 116
    :cond_4
    add-int/lit8 v6, v6, 0x8

    .line 117
    .line 118
    add-int/2addr v3, v6

    .line 119
    and-int/2addr v3, v5

    .line 120
    goto :goto_1
.end method

.method public final d(Ljava/lang/Object;)I
    .registers 38

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    if-eqz v1, :cond_0

    .line 6
    .line 7
    invoke-virtual {v1}, Ljava/lang/Object;->hashCode()I

    .line 8
    .line 9
    .line 10
    move-result v3

    .line 11
    goto :goto_0

    .line 12
    :cond_0
    const/4 v3, 0x0

    .line 13
    :goto_0
    const v4, -0x3361d2af    # -8.293031E7f

    .line 14
    .line 15
    .line 16
    mul-int/2addr v3, v4

    .line 17
    shl-int/lit8 v5, v3, 0x10

    .line 18
    .line 19
    xor-int/2addr v3, v5

    .line 20
    ushr-int/lit8 v5, v3, 0x7

    .line 21
    .line 22
    and-int/lit8 v3, v3, 0x7f

    .line 23
    .line 24
    iget v6, v0, Lx3;->c:I

    .line 25
    .line 26
    and-int v7, v5, v6

    .line 27
    .line 28
    const/4 v8, 0x0

    .line 29
    :goto_1
    iget-object v9, v0, Lx3;->a:[J

    .line 30
    .line 31
    shr-int/lit8 v10, v7, 0x3

    .line 32
    .line 33
    and-int/lit8 v11, v7, 0x7

    .line 34
    .line 35
    shl-int/lit8 v11, v11, 0x3

    .line 36
    .line 37
    aget-wide v12, v9, v10

    .line 38
    .line 39
    ushr-long/2addr v12, v11

    .line 40
    const/4 v14, 0x1

    .line 41
    add-int/2addr v10, v14

    .line 42
    aget-wide v15, v9, v10

    .line 43
    .line 44
    rsub-int/lit8 v9, v11, 0x40

    .line 45
    .line 46
    shl-long/2addr v15, v9

    .line 47
    int-to-long v9, v11

    .line 48
    neg-long v9, v9

    .line 49
    const/16 v11, 0x3f

    .line 50
    .line 51
    shr-long/2addr v9, v11

    .line 52
    and-long/2addr v15, v9

    .line 53
    or-long/2addr v12, v15

    .line 54
    int-to-long v9, v3

    .line 55
    const-wide v15, 0x101010101010101L

    .line 56
    .line 57
    .line 58
    .line 59
    .line 60
    mul-long v17, v9, v15

    .line 61
    .line 62
    move/from16 v19, v3

    .line 63
    .line 64
    const/4 v11, 0x0

    .line 65
    xor-long v2, v12, v17

    .line 66
    .line 67
    sub-long v15, v2, v15

    .line 68
    .line 69
    not-long v2, v2

    .line 70
    and-long/2addr v15, v2

    .line 71
    const-wide v2, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 72
    .line 73
    .line 74
    .line 75
    .line 76
    and-long/2addr v15, v2

    .line 77
    :goto_2
    const-wide/16 v17, 0x0

    .line 78
    .line 79
    cmp-long v20, v15, v17

    .line 80
    .line 81
    if-eqz v20, :cond_2

    .line 82
    .line 83
    invoke-static/range {v15 .. v16}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 84
    .line 85
    .line 86
    move-result v17

    .line 87
    shr-int/lit8 v17, v17, 0x3

    .line 88
    .line 89
    add-int v17, v7, v17

    .line 90
    .line 91
    and-int v17, v17, v6

    .line 92
    .line 93
    move-wide/from16 v20, v2

    .line 94
    .line 95
    iget-object v2, v0, Lx3;->b:[Ljava/lang/Object;

    .line 96
    .line 97
    aget-object v2, v2, v17

    .line 98
    .line 99
    invoke-static {v2, v1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 100
    .line 101
    .line 102
    move-result v2

    .line 103
    if-eqz v2, :cond_1

    .line 104
    .line 105
    return v17

    .line 106
    :cond_1
    const-wide/16 v2, 0x1

    .line 107
    .line 108
    sub-long v2, v15, v2

    .line 109
    .line 110
    and-long/2addr v15, v2

    .line 111
    move-wide/from16 v2, v20

    .line 112
    .line 113
    goto :goto_2

    .line 114
    :cond_2
    move-wide/from16 v20, v2

    .line 115
    .line 116
    not-long v2, v12

    .line 117
    const/4 v15, 0x6

    .line 118
    shl-long/2addr v2, v15

    .line 119
    and-long/2addr v12, v2

    .line 120
    and-long v12, v12, v20

    .line 121
    .line 122
    cmp-long v2, v12, v17

    .line 123
    .line 124
    const/16 v3, 0x8

    .line 125
    .line 126
    if-eqz v2, :cond_11

    .line 127
    .line 128
    invoke-virtual {v0, v5}, Lx3;->e(I)I

    .line 129
    .line 130
    .line 131
    move-result v1

    .line 132
    iget v2, v0, Lx3;->e:I

    .line 133
    .line 134
    const-wide/16 v12, 0xff

    .line 135
    .line 136
    if-nez v2, :cond_f

    .line 137
    .line 138
    iget-object v2, v0, Lx3;->a:[J

    .line 139
    .line 140
    shr-int/lit8 v8, v1, 0x3

    .line 141
    .line 142
    aget-wide v15, v2, v8

    .line 143
    .line 144
    and-int/lit8 v2, v1, 0x7

    .line 145
    .line 146
    shl-int/lit8 v2, v2, 0x3

    .line 147
    .line 148
    shr-long/2addr v15, v2

    .line 149
    and-long/2addr v15, v12

    .line 150
    const-wide/16 v17, 0xfe

    .line 151
    .line 152
    cmp-long v2, v15, v17

    .line 153
    .line 154
    if-eqz v2, :cond_f

    .line 155
    .line 156
    iget v1, v0, Lx3;->c:I

    .line 157
    .line 158
    if-le v1, v3, :cond_b

    .line 159
    .line 160
    iget v2, v0, Lx3;->d:I

    .line 161
    .line 162
    move/from16 v16, v3

    .line 163
    .line 164
    move v15, v4

    .line 165
    int-to-long v3, v2

    .line 166
    const/4 v2, 0x5

    .line 167
    shl-long/2addr v3, v2

    .line 168
    int-to-long v1, v1

    .line 169
    const-wide/16 v19, 0x19

    .line 170
    .line 171
    mul-long v1, v1, v19

    .line 172
    .line 173
    invoke-static {v3, v4, v1, v2}, Ljava/lang/Long;->compareUnsigned(JJ)I

    .line 174
    .line 175
    .line 176
    move-result v1

    .line 177
    if-gtz v1, :cond_a

    .line 178
    .line 179
    iget-object v1, v0, Lx3;->a:[J

    .line 180
    .line 181
    iget v2, v0, Lx3;->c:I

    .line 182
    .line 183
    iget-object v3, v0, Lx3;->b:[Ljava/lang/Object;

    .line 184
    .line 185
    invoke-static {v1, v2}, Ly5;->a([JI)V

    .line 186
    .line 187
    .line 188
    move v8, v11

    .line 189
    const/4 v6, -0x1

    .line 190
    const-wide/16 v19, 0x80

    .line 191
    .line 192
    :goto_3
    if-eq v8, v2, :cond_9

    .line 193
    .line 194
    shr-int/lit8 v7, v8, 0x3

    .line 195
    .line 196
    aget-wide v21, v1, v7

    .line 197
    .line 198
    and-int/lit8 v23, v8, 0x7

    .line 199
    .line 200
    shl-int/lit8 v23, v23, 0x3

    .line 201
    .line 202
    shr-long v21, v21, v23

    .line 203
    .line 204
    and-long v21, v21, v12

    .line 205
    .line 206
    cmp-long v24, v21, v19

    .line 207
    .line 208
    if-nez v24, :cond_3

    .line 209
    .line 210
    add-int/lit8 v6, v8, 0x1

    .line 211
    .line 212
    move/from16 v35, v8

    .line 213
    .line 214
    move v8, v6

    .line 215
    move/from16 v6, v35

    .line 216
    .line 217
    goto :goto_3

    .line 218
    :cond_3
    cmp-long v21, v21, v17

    .line 219
    .line 220
    if-eqz v21, :cond_4

    .line 221
    .line 222
    add-int/lit8 v8, v8, 0x1

    .line 223
    .line 224
    goto :goto_3

    .line 225
    :cond_4
    aget-object v21, v3, v8

    .line 226
    .line 227
    if-eqz v21, :cond_5

    .line 228
    .line 229
    invoke-virtual/range {v21 .. v21}, Ljava/lang/Object;->hashCode()I

    .line 230
    .line 231
    .line 232
    move-result v21

    .line 233
    goto :goto_4

    .line 234
    :cond_5
    move/from16 v21, v11

    .line 235
    .line 236
    :goto_4
    mul-int v21, v21, v15

    .line 237
    .line 238
    shl-int/lit8 v22, v21, 0x10

    .line 239
    .line 240
    xor-int v21, v21, v22

    .line 241
    .line 242
    move/from16 v22, v11

    .line 243
    .line 244
    ushr-int/lit8 v11, v21, 0x7

    .line 245
    .line 246
    invoke-virtual {v0, v11}, Lx3;->e(I)I

    .line 247
    .line 248
    .line 249
    move-result v24

    .line 250
    and-int/2addr v11, v2

    .line 251
    sub-int v25, v24, v11

    .line 252
    .line 253
    and-int v25, v25, v2

    .line 254
    .line 255
    move-wide/from16 v26, v12

    .line 256
    .line 257
    div-int/lit8 v12, v25, 0x8

    .line 258
    .line 259
    sub-int v11, v8, v11

    .line 260
    .line 261
    and-int/2addr v11, v2

    .line 262
    div-int/lit8 v11, v11, 0x8

    .line 263
    .line 264
    const-wide v28, 0xffffffffffffffL

    .line 265
    .line 266
    .line 267
    .line 268
    .line 269
    const-wide/high16 v30, -0x8000000000000000L

    .line 270
    .line 271
    if-ne v12, v11, :cond_6

    .line 272
    .line 273
    and-int/lit8 v11, v21, 0x7f

    .line 274
    .line 275
    int-to-long v11, v11

    .line 276
    aget-wide v24, v1, v7

    .line 277
    .line 278
    move v13, v14

    .line 279
    move/from16 v32, v15

    .line 280
    .line 281
    shl-long v14, v26, v23

    .line 282
    .line 283
    not-long v14, v14

    .line 284
    and-long v24, v24, v14

    .line 285
    .line 286
    shl-long v11, v11, v23

    .line 287
    .line 288
    or-long v24, v24, v11

    .line 289
    .line 290
    aput-wide v24, v1, v7

    .line 291
    .line 292
    array-length v7, v1

    .line 293
    sub-int/2addr v7, v13

    .line 294
    aget-wide v11, v1, v22

    .line 295
    .line 296
    and-long v11, v11, v28

    .line 297
    .line 298
    or-long v11, v11, v30

    .line 299
    .line 300
    aput-wide v11, v1, v7

    .line 301
    .line 302
    add-int/lit8 v8, v8, 0x1

    .line 303
    .line 304
    move v14, v13

    .line 305
    :goto_5
    move/from16 v11, v22

    .line 306
    .line 307
    move-wide/from16 v12, v26

    .line 308
    .line 309
    move/from16 v15, v32

    .line 310
    .line 311
    goto :goto_3

    .line 312
    :cond_6
    move v13, v14

    .line 313
    move/from16 v32, v15

    .line 314
    .line 315
    shr-int/lit8 v11, v24, 0x3

    .line 316
    .line 317
    aget-wide v14, v1, v11

    .line 318
    .line 319
    and-int/lit8 v12, v24, 0x7

    .line 320
    .line 321
    shl-int/lit8 v12, v12, 0x3

    .line 322
    .line 323
    shr-long v33, v14, v12

    .line 324
    .line 325
    and-long v33, v33, v26

    .line 326
    .line 327
    cmp-long v25, v33, v19

    .line 328
    .line 329
    if-nez v25, :cond_7

    .line 330
    .line 331
    and-int/lit8 v6, v21, 0x7f

    .line 332
    .line 333
    move/from16 p1, v13

    .line 334
    .line 335
    move-wide/from16 v33, v14

    .line 336
    .line 337
    int-to-long v13, v6

    .line 338
    move v15, v5

    .line 339
    shl-long v4, v26, v12

    .line 340
    .line 341
    not-long v4, v4

    .line 342
    and-long v4, v33, v4

    .line 343
    .line 344
    shl-long/2addr v13, v12

    .line 345
    or-long/2addr v4, v13

    .line 346
    aput-wide v4, v1, v11

    .line 347
    .line 348
    aget-wide v4, v1, v7

    .line 349
    .line 350
    shl-long v12, v26, v23

    .line 351
    .line 352
    not-long v11, v12

    .line 353
    and-long/2addr v4, v11

    .line 354
    shl-long v11, v19, v23

    .line 355
    .line 356
    or-long/2addr v4, v11

    .line 357
    aput-wide v4, v1, v7

    .line 358
    .line 359
    aget-object v4, v3, v8

    .line 360
    .line 361
    aput-object v4, v3, v24

    .line 362
    .line 363
    const/4 v4, 0x0

    .line 364
    aput-object v4, v3, v8

    .line 365
    .line 366
    move v6, v8

    .line 367
    goto :goto_6

    .line 368
    :cond_7
    move/from16 p1, v13

    .line 369
    .line 370
    move-wide/from16 v33, v14

    .line 371
    .line 372
    move v15, v5

    .line 373
    and-int/lit8 v4, v21, 0x7f

    .line 374
    .line 375
    int-to-long v4, v4

    .line 376
    shl-long v13, v26, v12

    .line 377
    .line 378
    not-long v13, v13

    .line 379
    and-long v13, v33, v13

    .line 380
    .line 381
    shl-long/2addr v4, v12

    .line 382
    or-long/2addr v13, v4

    .line 383
    aput-wide v13, v1, v11

    .line 384
    .line 385
    const/4 v4, -0x1

    .line 386
    if-ne v6, v4, :cond_8

    .line 387
    .line 388
    add-int/lit8 v5, v8, 0x1

    .line 389
    .line 390
    invoke-static {v1, v5, v2}, Ly5;->b([JII)I

    .line 391
    .line 392
    .line 393
    move-result v6

    .line 394
    :cond_8
    aget-object v5, v3, v24

    .line 395
    .line 396
    aput-object v5, v3, v6

    .line 397
    .line 398
    aget-object v5, v3, v8

    .line 399
    .line 400
    aput-object v5, v3, v24

    .line 401
    .line 402
    aget-object v5, v3, v6

    .line 403
    .line 404
    aput-object v5, v3, v8

    .line 405
    .line 406
    add-int/lit8 v8, v8, -0x1

    .line 407
    .line 408
    :goto_6
    array-length v5, v1

    .line 409
    add-int/lit8 v5, v5, -0x1

    .line 410
    .line 411
    aget-wide v11, v1, v22

    .line 412
    .line 413
    and-long v11, v11, v28

    .line 414
    .line 415
    or-long v11, v11, v30

    .line 416
    .line 417
    aput-wide v11, v1, v5

    .line 418
    .line 419
    add-int/lit8 v8, v8, 0x1

    .line 420
    .line 421
    move/from16 v14, p1

    .line 422
    .line 423
    move v5, v15

    .line 424
    goto :goto_5

    .line 425
    :cond_9
    move v15, v5

    .line 426
    move/from16 v22, v11

    .line 427
    .line 428
    move-wide/from16 v26, v12

    .line 429
    .line 430
    move/from16 p1, v14

    .line 431
    .line 432
    iget v1, v0, Lx3;->c:I

    .line 433
    .line 434
    invoke-static {v1}, Ly5;->c(I)I

    .line 435
    .line 436
    .line 437
    move-result v1

    .line 438
    iget v2, v0, Lx3;->d:I

    .line 439
    .line 440
    sub-int/2addr v1, v2

    .line 441
    iput v1, v0, Lx3;->e:I

    .line 442
    .line 443
    goto/16 :goto_b

    .line 444
    .line 445
    :cond_a
    move/from16 v32, v15

    .line 446
    .line 447
    move/from16 v22, v11

    .line 448
    .line 449
    move-wide/from16 v26, v12

    .line 450
    .line 451
    move/from16 p1, v14

    .line 452
    .line 453
    const-wide/16 v19, 0x80

    .line 454
    .line 455
    move v15, v5

    .line 456
    goto :goto_7

    .line 457
    :cond_b
    move/from16 v32, v4

    .line 458
    .line 459
    move v15, v5

    .line 460
    move/from16 v22, v11

    .line 461
    .line 462
    move-wide/from16 v26, v12

    .line 463
    .line 464
    move/from16 p1, v14

    .line 465
    .line 466
    const-wide/16 v19, 0x80

    .line 467
    .line 468
    :goto_7
    iget v1, v0, Lx3;->c:I

    .line 469
    .line 470
    invoke-static {v1}, Ly5;->d(I)I

    .line 471
    .line 472
    .line 473
    move-result v1

    .line 474
    iget-object v2, v0, Lx3;->a:[J

    .line 475
    .line 476
    iget-object v3, v0, Lx3;->b:[Ljava/lang/Object;

    .line 477
    .line 478
    iget v4, v0, Lx3;->c:I

    .line 479
    .line 480
    invoke-virtual {v0, v1}, Lx3;->f(I)V

    .line 481
    .line 482
    .line 483
    iget-object v1, v0, Lx3;->a:[J

    .line 484
    .line 485
    iget-object v5, v0, Lx3;->b:[Ljava/lang/Object;

    .line 486
    .line 487
    iget v6, v0, Lx3;->c:I

    .line 488
    .line 489
    move/from16 v7, v22

    .line 490
    .line 491
    :goto_8
    if-ge v7, v4, :cond_e

    .line 492
    .line 493
    shr-int/lit8 v8, v7, 0x3

    .line 494
    .line 495
    aget-wide v11, v2, v8

    .line 496
    .line 497
    and-int/lit8 v8, v7, 0x7

    .line 498
    .line 499
    shl-int/lit8 v8, v8, 0x3

    .line 500
    .line 501
    shr-long/2addr v11, v8

    .line 502
    and-long v11, v11, v26

    .line 503
    .line 504
    cmp-long v8, v11, v19

    .line 505
    .line 506
    if-gez v8, :cond_d

    .line 507
    .line 508
    aget-object v8, v3, v7

    .line 509
    .line 510
    if-eqz v8, :cond_c

    .line 511
    .line 512
    invoke-virtual {v8}, Ljava/lang/Object;->hashCode()I

    .line 513
    .line 514
    .line 515
    move-result v11

    .line 516
    goto :goto_9

    .line 517
    :cond_c
    move/from16 v11, v22

    .line 518
    .line 519
    :goto_9
    mul-int v11, v11, v32

    .line 520
    .line 521
    shl-int/lit8 v12, v11, 0x10

    .line 522
    .line 523
    xor-int/2addr v11, v12

    .line 524
    ushr-int/lit8 v12, v11, 0x7

    .line 525
    .line 526
    invoke-virtual {v0, v12}, Lx3;->e(I)I

    .line 527
    .line 528
    .line 529
    move-result v12

    .line 530
    and-int/lit8 v11, v11, 0x7f

    .line 531
    .line 532
    int-to-long v13, v11

    .line 533
    shr-int/lit8 v11, v12, 0x3

    .line 534
    .line 535
    and-int/lit8 v16, v12, 0x7

    .line 536
    .line 537
    shl-int/lit8 v16, v16, 0x3

    .line 538
    .line 539
    aget-wide v17, v1, v11

    .line 540
    .line 541
    move-object/from16 v23, v1

    .line 542
    .line 543
    move-object/from16 v21, v2

    .line 544
    .line 545
    shl-long v1, v26, v16

    .line 546
    .line 547
    not-long v1, v1

    .line 548
    and-long v17, v17, v1

    .line 549
    .line 550
    shl-long v13, v13, v16

    .line 551
    .line 552
    or-long v17, v17, v13

    .line 553
    .line 554
    aput-wide v17, v23, v11

    .line 555
    .line 556
    add-int/lit8 v1, v12, -0x7

    .line 557
    .line 558
    and-int/2addr v1, v6

    .line 559
    and-int/lit8 v2, v6, 0x7

    .line 560
    .line 561
    add-int/2addr v1, v2

    .line 562
    shr-int/lit8 v1, v1, 0x3

    .line 563
    .line 564
    aput-wide v17, v23, v1

    .line 565
    .line 566
    aput-object v8, v5, v12

    .line 567
    .line 568
    goto :goto_a

    .line 569
    :cond_d
    move-object/from16 v23, v1

    .line 570
    .line 571
    move-object/from16 v21, v2

    .line 572
    .line 573
    :goto_a
    add-int/lit8 v7, v7, 0x1

    .line 574
    .line 575
    move-object/from16 v2, v21

    .line 576
    .line 577
    move-object/from16 v1, v23

    .line 578
    .line 579
    goto :goto_8

    .line 580
    :cond_e
    :goto_b
    invoke-virtual {v0, v15}, Lx3;->e(I)I

    .line 581
    .line 582
    .line 583
    move-result v1

    .line 584
    goto :goto_c

    .line 585
    :cond_f
    move/from16 v22, v11

    .line 586
    .line 587
    move-wide/from16 v26, v12

    .line 588
    .line 589
    move/from16 p1, v14

    .line 590
    .line 591
    const-wide/16 v19, 0x80

    .line 592
    .line 593
    :goto_c
    iget v2, v0, Lx3;->d:I

    .line 594
    .line 595
    add-int/lit8 v2, v2, 0x1

    .line 596
    .line 597
    iput v2, v0, Lx3;->d:I

    .line 598
    .line 599
    iget v2, v0, Lx3;->e:I

    .line 600
    .line 601
    iget-object v3, v0, Lx3;->a:[J

    .line 602
    .line 603
    shr-int/lit8 v4, v1, 0x3

    .line 604
    .line 605
    aget-wide v5, v3, v4

    .line 606
    .line 607
    and-int/lit8 v7, v1, 0x7

    .line 608
    .line 609
    shl-int/lit8 v7, v7, 0x3

    .line 610
    .line 611
    shr-long v11, v5, v7

    .line 612
    .line 613
    and-long v11, v11, v26

    .line 614
    .line 615
    cmp-long v8, v11, v19

    .line 616
    .line 617
    if-nez v8, :cond_10

    .line 618
    .line 619
    move/from16 v22, p1

    .line 620
    .line 621
    :cond_10
    sub-int v2, v2, v22

    .line 622
    .line 623
    iput v2, v0, Lx3;->e:I

    .line 624
    .line 625
    iget v0, v0, Lx3;->c:I

    .line 626
    .line 627
    shl-long v12, v26, v7

    .line 628
    .line 629
    not-long v11, v12

    .line 630
    and-long/2addr v5, v11

    .line 631
    shl-long/2addr v9, v7

    .line 632
    or-long/2addr v5, v9

    .line 633
    aput-wide v5, v3, v4

    .line 634
    .line 635
    add-int/lit8 v2, v1, -0x7

    .line 636
    .line 637
    and-int/2addr v2, v0

    .line 638
    and-int/lit8 v0, v0, 0x7

    .line 639
    .line 640
    add-int/2addr v2, v0

    .line 641
    shr-int/lit8 v2, v2, 0x3

    .line 642
    .line 643
    aput-wide v5, v3, v2

    .line 644
    .line 645
    return v1

    .line 646
    :cond_11
    move/from16 v16, v3

    .line 647
    .line 648
    add-int/lit8 v8, v8, 0x8

    .line 649
    .line 650
    add-int/2addr v7, v8

    .line 651
    and-int/2addr v7, v6

    .line 652
    move/from16 v3, v19

    .line 653
    .line 654
    goto/16 :goto_1
.end method

.method public final e(I)I
    .registers 11

    .line 1
    iget v0, p0, Lx3;->c:I

    .line 2
    .line 3
    and-int/2addr p1, v0

    .line 4
    const/4 v1, 0x0

    .line 5
    :goto_0
    iget-object v2, p0, Lx3;->a:[J

    .line 6
    .line 7
    shr-int/lit8 v3, p1, 0x3

    .line 8
    .line 9
    and-int/lit8 v4, p1, 0x7

    .line 10
    .line 11
    shl-int/lit8 v4, v4, 0x3

    .line 12
    .line 13
    aget-wide v5, v2, v3

    .line 14
    .line 15
    ushr-long/2addr v5, v4

    .line 16
    add-int/lit8 v3, v3, 0x1

    .line 17
    .line 18
    aget-wide v7, v2, v3

    .line 19
    .line 20
    rsub-int/lit8 v2, v4, 0x40

    .line 21
    .line 22
    shl-long/2addr v7, v2

    .line 23
    int-to-long v2, v4

    .line 24
    neg-long v2, v2

    .line 25
    const/16 v4, 0x3f

    .line 26
    .line 27
    shr-long/2addr v2, v4

    .line 28
    and-long/2addr v7, v2

    .line 29
    or-long/2addr v5, v7

    .line 30
    not-long v2, v5

    .line 31
    const/4 v4, 0x7

    .line 32
    shl-long/2addr v2, v4

    .line 33
    and-long/2addr v5, v2

    .line 34
    const-wide v2, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 35
    .line 36
    .line 37
    .line 38
    .line 39
    and-long/2addr v5, v2

    .line 40
    const-wide/16 v2, 0x0

    .line 41
    .line 42
    cmp-long v2, v5, v2

    .line 43
    .line 44
    if-eqz v2, :cond_0

    .line 45
    .line 46
    invoke-static {v5, v6}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 47
    .line 48
    .line 49
    move-result p0

    .line 50
    shr-int/lit8 p0, p0, 0x3

    .line 51
    .line 52
    add-int/2addr p1, p0

    .line 53
    and-int/2addr p1, v0

    .line 54
    return p1

    .line 55
    :cond_0
    add-int/lit8 v1, v1, 0x8

    .line 56
    .line 57
    add-int/2addr p1, v1

    .line 58
    and-int/2addr p1, v0

    .line 59
    goto :goto_0
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 16

    .line 1
    const/4 v0, 0x1

    .line 2
    if-ne p1, p0, :cond_0

    .line 3
    .line 4
    return v0

    .line 5
    :cond_0
    instance-of v1, p1, Lx3;

    .line 6
    .line 7
    const/4 v2, 0x0

    .line 8
    if-nez v1, :cond_1

    .line 9
    .line 10
    return v2

    .line 11
    :cond_1
    check-cast p1, Lx3;

    .line 12
    .line 13
    iget v1, p1, Lx3;->d:I

    .line 14
    .line 15
    iget v3, p0, Lx3;->d:I

    .line 16
    .line 17
    if-eq v1, v3, :cond_2

    .line 18
    .line 19
    return v2

    .line 20
    :cond_2
    iget-object v1, p0, Lx3;->b:[Ljava/lang/Object;

    .line 21
    .line 22
    iget-object p0, p0, Lx3;->a:[J

    .line 23
    .line 24
    array-length v3, p0

    .line 25
    add-int/lit8 v3, v3, -0x2

    .line 26
    .line 27
    if-ltz v3, :cond_6

    .line 28
    .line 29
    move v4, v2

    .line 30
    :goto_0
    aget-wide v5, p0, v4

    .line 31
    .line 32
    not-long v7, v5

    .line 33
    const/4 v9, 0x7

    .line 34
    shl-long/2addr v7, v9

    .line 35
    and-long/2addr v7, v5

    .line 36
    const-wide v9, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 37
    .line 38
    .line 39
    .line 40
    .line 41
    and-long/2addr v7, v9

    .line 42
    cmp-long v7, v7, v9

    .line 43
    .line 44
    if-eqz v7, :cond_5

    .line 45
    .line 46
    sub-int v7, v4, v3

    .line 47
    .line 48
    not-int v7, v7

    .line 49
    ushr-int/lit8 v7, v7, 0x1f

    .line 50
    .line 51
    const/16 v8, 0x8

    .line 52
    .line 53
    rsub-int/lit8 v7, v7, 0x8

    .line 54
    .line 55
    move v9, v2

    .line 56
    :goto_1
    if-ge v9, v7, :cond_4

    .line 57
    .line 58
    const-wide/16 v10, 0xff

    .line 59
    .line 60
    and-long/2addr v10, v5

    .line 61
    const-wide/16 v12, 0x80

    .line 62
    .line 63
    cmp-long v10, v10, v12

    .line 64
    .line 65
    if-gez v10, :cond_3

    .line 66
    .line 67
    shl-int/lit8 v10, v4, 0x3

    .line 68
    .line 69
    add-int/2addr v10, v9

    .line 70
    aget-object v10, v1, v10

    .line 71
    .line 72
    invoke-virtual {p1, v10}, Lx3;->c(Ljava/lang/Object;)Z

    .line 73
    .line 74
    .line 75
    move-result v10

    .line 76
    if-nez v10, :cond_3

    .line 77
    .line 78
    return v2

    .line 79
    :cond_3
    shr-long/2addr v5, v8

    .line 80
    add-int/lit8 v9, v9, 0x1

    .line 81
    .line 82
    goto :goto_1

    .line 83
    :cond_4
    if-ne v7, v8, :cond_6

    .line 84
    .line 85
    :cond_5
    if-eq v4, v3, :cond_6

    .line 86
    .line 87
    add-int/lit8 v4, v4, 0x1

    .line 88
    .line 89
    goto :goto_0

    .line 90
    :cond_6
    return v0
.end method

.method public final f(I)V
    .registers 11

    .line 1
    if-lez p1, :cond_0

    .line 2
    .line 3
    invoke-static {p1}, Ly5;->e(I)I

    .line 4
    .line 5
    .line 6
    move-result p1

    .line 7
    const/4 v0, 0x7

    .line 8
    invoke-static {v0, p1}, Ljava/lang/Math;->max(II)I

    .line 9
    .line 10
    .line 11
    move-result p1

    .line 12
    goto :goto_0

    .line 13
    :cond_0
    const/4 p1, 0x0

    .line 14
    :goto_0
    iput p1, p0, Lx3;->c:I

    .line 15
    .line 16
    if-nez p1, :cond_1

    .line 17
    .line 18
    sget-object v0, Ly5;->a:[J

    .line 19
    .line 20
    goto :goto_1

    .line 21
    :cond_1
    add-int/lit8 v0, p1, 0xf

    .line 22
    .line 23
    and-int/lit8 v0, v0, -0x8

    .line 24
    .line 25
    shr-int/lit8 v0, v0, 0x3

    .line 26
    .line 27
    new-array v0, v0, [J

    .line 28
    .line 29
    invoke-static {v0}, Li;->r([J)V

    .line 30
    .line 31
    .line 32
    :goto_1
    iput-object v0, p0, Lx3;->a:[J

    .line 33
    .line 34
    shr-int/lit8 v1, p1, 0x3

    .line 35
    .line 36
    and-int/lit8 v2, p1, 0x7

    .line 37
    .line 38
    shl-int/lit8 v2, v2, 0x3

    .line 39
    .line 40
    aget-wide v3, v0, v1

    .line 41
    .line 42
    const-wide/16 v5, 0xff

    .line 43
    .line 44
    shl-long/2addr v5, v2

    .line 45
    not-long v7, v5

    .line 46
    and-long/2addr v3, v7

    .line 47
    or-long/2addr v3, v5

    .line 48
    aput-wide v3, v0, v1

    .line 49
    .line 50
    iget v0, p0, Lx3;->c:I

    .line 51
    .line 52
    invoke-static {v0}, Ly5;->c(I)I

    .line 53
    .line 54
    .line 55
    move-result v0

    .line 56
    iget v1, p0, Lx3;->d:I

    .line 57
    .line 58
    sub-int/2addr v0, v1

    .line 59
    iput v0, p0, Lx3;->e:I

    .line 60
    .line 61
    new-array p1, p1, [Ljava/lang/Object;

    .line 62
    .line 63
    iput-object p1, p0, Lx3;->b:[Ljava/lang/Object;

    .line 64
    .line 65
    return-void
.end method

.method public final g()Z
    .registers 1

    .line 1
    iget p0, p0, Lx3;->d:I

    .line 2
    .line 3
    if-nez p0, :cond_0

    .line 4
    .line 5
    const/4 p0, 0x1

    .line 6
    return p0

    .line 7
    :cond_0
    const/4 p0, 0x0

    .line 8
    return p0
.end method

.method public final h()Z
    .registers 1

    .line 1
    iget p0, p0, Lx3;->d:I

    .line 2
    .line 3
    if-eqz p0, :cond_0

    .line 4
    .line 5
    const/4 p0, 0x1

    .line 6
    return p0

    .line 7
    :cond_0
    const/4 p0, 0x0

    .line 8
    return p0
.end method

.method public final hashCode()I
    .registers 15

    .line 1
    iget-object v0, p0, Lx3;->b:[Ljava/lang/Object;

    .line 2
    .line 3
    iget-object p0, p0, Lx3;->a:[J

    .line 4
    .line 5
    array-length v1, p0

    .line 6
    add-int/lit8 v1, v1, -0x2

    .line 7
    .line 8
    const/4 v2, 0x0

    .line 9
    if-ltz v1, :cond_5

    .line 10
    .line 11
    move v3, v2

    .line 12
    move v4, v3

    .line 13
    :goto_0
    aget-wide v5, p0, v3

    .line 14
    .line 15
    not-long v7, v5

    .line 16
    const/4 v9, 0x7

    .line 17
    shl-long/2addr v7, v9

    .line 18
    and-long/2addr v7, v5

    .line 19
    const-wide v9, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 20
    .line 21
    .line 22
    .line 23
    .line 24
    and-long/2addr v7, v9

    .line 25
    cmp-long v7, v7, v9

    .line 26
    .line 27
    if-eqz v7, :cond_3

    .line 28
    .line 29
    sub-int v7, v3, v1

    .line 30
    .line 31
    not-int v7, v7

    .line 32
    ushr-int/lit8 v7, v7, 0x1f

    .line 33
    .line 34
    const/16 v8, 0x8

    .line 35
    .line 36
    rsub-int/lit8 v7, v7, 0x8

    .line 37
    .line 38
    move v9, v2

    .line 39
    :goto_1
    if-ge v9, v7, :cond_2

    .line 40
    .line 41
    const-wide/16 v10, 0xff

    .line 42
    .line 43
    and-long/2addr v10, v5

    .line 44
    const-wide/16 v12, 0x80

    .line 45
    .line 46
    cmp-long v10, v10, v12

    .line 47
    .line 48
    if-gez v10, :cond_1

    .line 49
    .line 50
    shl-int/lit8 v10, v3, 0x3

    .line 51
    .line 52
    add-int/2addr v10, v9

    .line 53
    aget-object v10, v0, v10

    .line 54
    .line 55
    if-eqz v10, :cond_0

    .line 56
    .line 57
    invoke-virtual {v10}, Ljava/lang/Object;->hashCode()I

    .line 58
    .line 59
    .line 60
    move-result v10

    .line 61
    goto :goto_2

    .line 62
    :cond_0
    move v10, v2

    .line 63
    :goto_2
    add-int/2addr v4, v10

    .line 64
    :cond_1
    shr-long/2addr v5, v8

    .line 65
    add-int/lit8 v9, v9, 0x1

    .line 66
    .line 67
    goto :goto_1

    .line 68
    :cond_2
    if-eq v7, v8, :cond_3

    .line 69
    .line 70
    return v4

    .line 71
    :cond_3
    if-eq v3, v1, :cond_4

    .line 72
    .line 73
    add-int/lit8 v3, v3, 0x1

    .line 74
    .line 75
    goto :goto_0

    .line 76
    :cond_4
    return v4

    .line 77
    :cond_5
    return v2
.end method

.method public final i(Ljava/lang/Object;)Z
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    if-eqz v1, :cond_0

    .line 7
    .line 8
    invoke-virtual {v1}, Ljava/lang/Object;->hashCode()I

    .line 9
    .line 10
    .line 11
    move-result v3

    .line 12
    goto :goto_0

    .line 13
    :cond_0
    move v3, v2

    .line 14
    :goto_0
    const v4, -0x3361d2af    # -8.293031E7f

    .line 15
    .line 16
    .line 17
    mul-int/2addr v3, v4

    .line 18
    shl-int/lit8 v4, v3, 0x10

    .line 19
    .line 20
    xor-int/2addr v3, v4

    .line 21
    and-int/lit8 v4, v3, 0x7f

    .line 22
    .line 23
    iget v5, v0, Lx3;->c:I

    .line 24
    .line 25
    ushr-int/lit8 v3, v3, 0x7

    .line 26
    .line 27
    and-int/2addr v3, v5

    .line 28
    move v6, v2

    .line 29
    :goto_1
    iget-object v7, v0, Lx3;->a:[J

    .line 30
    .line 31
    shr-int/lit8 v8, v3, 0x3

    .line 32
    .line 33
    and-int/lit8 v9, v3, 0x7

    .line 34
    .line 35
    shl-int/lit8 v9, v9, 0x3

    .line 36
    .line 37
    aget-wide v10, v7, v8

    .line 38
    .line 39
    ushr-long/2addr v10, v9

    .line 40
    const/4 v12, 0x1

    .line 41
    add-int/2addr v8, v12

    .line 42
    aget-wide v13, v7, v8

    .line 43
    .line 44
    rsub-int/lit8 v7, v9, 0x40

    .line 45
    .line 46
    shl-long/2addr v13, v7

    .line 47
    int-to-long v7, v9

    .line 48
    neg-long v7, v7

    .line 49
    const/16 v9, 0x3f

    .line 50
    .line 51
    shr-long/2addr v7, v9

    .line 52
    and-long/2addr v13, v7

    .line 53
    or-long/2addr v10, v13

    .line 54
    int-to-long v7, v4

    .line 55
    const-wide v13, 0x101010101010101L

    .line 56
    .line 57
    .line 58
    .line 59
    .line 60
    mul-long/2addr v7, v13

    .line 61
    xor-long/2addr v7, v10

    .line 62
    sub-long v13, v7, v13

    .line 63
    .line 64
    not-long v7, v7

    .line 65
    and-long/2addr v13, v7

    .line 66
    const-wide v7, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 67
    .line 68
    .line 69
    .line 70
    .line 71
    and-long/2addr v13, v7

    .line 72
    :goto_2
    const-wide/16 v15, 0x0

    .line 73
    .line 74
    cmp-long v9, v13, v15

    .line 75
    .line 76
    if-eqz v9, :cond_1

    .line 77
    .line 78
    invoke-static {v13, v14}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 79
    .line 80
    .line 81
    move-result v9

    .line 82
    shr-int/lit8 v9, v9, 0x3

    .line 83
    .line 84
    add-int/2addr v9, v3

    .line 85
    and-int/2addr v9, v5

    .line 86
    iget-object v15, v0, Lx3;->b:[Ljava/lang/Object;

    .line 87
    .line 88
    aget-object v15, v15, v9

    .line 89
    .line 90
    invoke-static {v15, v1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 91
    .line 92
    .line 93
    move-result v15

    .line 94
    if-nez v15, :cond_2

    .line 95
    .line 96
    const-wide/16 v15, 0x1

    .line 97
    .line 98
    sub-long v15, v13, v15

    .line 99
    .line 100
    and-long/2addr v13, v15

    .line 101
    goto :goto_2

    .line 102
    :cond_1
    not-long v13, v10

    .line 103
    const/4 v9, 0x6

    .line 104
    shl-long/2addr v13, v9

    .line 105
    and-long/2addr v10, v13

    .line 106
    and-long/2addr v10, v7

    .line 107
    cmp-long v7, v10, v15

    .line 108
    .line 109
    if-eqz v7, :cond_5

    .line 110
    .line 111
    const/4 v9, -0x1

    .line 112
    :cond_2
    if-ltz v9, :cond_3

    .line 113
    .line 114
    move v2, v12

    .line 115
    :cond_3
    if-eqz v2, :cond_4

    .line 116
    .line 117
    invoke-virtual {v0, v9}, Lx3;->j(I)V

    .line 118
    .line 119
    .line 120
    :cond_4
    return v2

    .line 121
    :cond_5
    add-int/lit8 v6, v6, 0x8

    .line 122
    .line 123
    add-int/2addr v3, v6

    .line 124
    and-int/2addr v3, v5

    .line 125
    goto :goto_1
.end method

.method public final j(I)V
    .registers 10

    .line 1
    iget v0, p0, Lx3;->d:I

    .line 2
    .line 3
    add-int/lit8 v0, v0, -0x1

    .line 4
    .line 5
    iput v0, p0, Lx3;->d:I

    .line 6
    .line 7
    iget-object v0, p0, Lx3;->a:[J

    .line 8
    .line 9
    iget v1, p0, Lx3;->c:I

    .line 10
    .line 11
    shr-int/lit8 v2, p1, 0x3

    .line 12
    .line 13
    and-int/lit8 v3, p1, 0x7

    .line 14
    .line 15
    shl-int/lit8 v3, v3, 0x3

    .line 16
    .line 17
    aget-wide v4, v0, v2

    .line 18
    .line 19
    const-wide/16 v6, 0xff

    .line 20
    .line 21
    shl-long/2addr v6, v3

    .line 22
    not-long v6, v6

    .line 23
    and-long/2addr v4, v6

    .line 24
    const-wide/16 v6, 0xfe

    .line 25
    .line 26
    shl-long/2addr v6, v3

    .line 27
    or-long/2addr v4, v6

    .line 28
    aput-wide v4, v0, v2

    .line 29
    .line 30
    add-int/lit8 v2, p1, -0x7

    .line 31
    .line 32
    and-int/2addr v2, v1

    .line 33
    and-int/lit8 v1, v1, 0x7

    .line 34
    .line 35
    add-int/2addr v2, v1

    .line 36
    shr-int/lit8 v2, v2, 0x3

    .line 37
    .line 38
    aput-wide v4, v0, v2

    .line 39
    .line 40
    iget-object p0, p0, Lx3;->b:[Ljava/lang/Object;

    .line 41
    .line 42
    const/4 v0, 0x0

    .line 43
    aput-object v0, p0, p1

    .line 44
    .line 45
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 18

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    new-instance v1, Ljava/lang/StringBuilder;

    .line 4
    .line 5
    const-string v2, "["

    .line 6
    .line 7
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 8
    .line 9
    .line 10
    iget-object v2, v0, Lx3;->b:[Ljava/lang/Object;

    .line 11
    .line 12
    iget-object v3, v0, Lx3;->a:[J

    .line 13
    .line 14
    array-length v4, v3

    .line 15
    add-int/lit8 v4, v4, -0x2

    .line 16
    .line 17
    if-ltz v4, :cond_6

    .line 18
    .line 19
    const/4 v5, 0x0

    .line 20
    move v6, v5

    .line 21
    move v7, v6

    .line 22
    :goto_0
    aget-wide v8, v3, v6

    .line 23
    .line 24
    not-long v10, v8

    .line 25
    const/4 v12, 0x7

    .line 26
    shl-long/2addr v10, v12

    .line 27
    and-long/2addr v10, v8

    .line 28
    const-wide v12, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 29
    .line 30
    .line 31
    .line 32
    .line 33
    and-long/2addr v10, v12

    .line 34
    cmp-long v10, v10, v12

    .line 35
    .line 36
    if-eqz v10, :cond_5

    .line 37
    .line 38
    sub-int v10, v6, v4

    .line 39
    .line 40
    not-int v10, v10

    .line 41
    ushr-int/lit8 v10, v10, 0x1f

    .line 42
    .line 43
    const/16 v11, 0x8

    .line 44
    .line 45
    rsub-int/lit8 v10, v10, 0x8

    .line 46
    .line 47
    move v12, v5

    .line 48
    :goto_1
    if-ge v12, v10, :cond_4

    .line 49
    .line 50
    const-wide/16 v13, 0xff

    .line 51
    .line 52
    and-long/2addr v13, v8

    .line 53
    const-wide/16 v15, 0x80

    .line 54
    .line 55
    cmp-long v13, v13, v15

    .line 56
    .line 57
    if-gez v13, :cond_3

    .line 58
    .line 59
    shl-int/lit8 v13, v6, 0x3

    .line 60
    .line 61
    add-int/2addr v13, v12

    .line 62
    aget-object v13, v2, v13

    .line 63
    .line 64
    const/4 v14, -0x1

    .line 65
    if-ne v7, v14, :cond_0

    .line 66
    .line 67
    const-string v0, "..."

    .line 68
    .line 69
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/CharSequence;)Ljava/lang/StringBuilder;

    .line 70
    .line 71
    .line 72
    goto :goto_3

    .line 73
    :cond_0
    if-eqz v7, :cond_1

    .line 74
    .line 75
    const-string v14, ", "

    .line 76
    .line 77
    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/CharSequence;)Ljava/lang/StringBuilder;

    .line 78
    .line 79
    .line 80
    :cond_1
    if-ne v13, v0, :cond_2

    .line 81
    .line 82
    const-string v13, "(this)"

    .line 83
    .line 84
    goto :goto_2

    .line 85
    :cond_2
    invoke-static {v13}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    .line 86
    .line 87
    .line 88
    move-result-object v13

    .line 89
    :goto_2
    invoke-virtual {v1, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/CharSequence;)Ljava/lang/StringBuilder;

    .line 90
    .line 91
    .line 92
    add-int/lit8 v7, v7, 0x1

    .line 93
    .line 94
    :cond_3
    shr-long/2addr v8, v11

    .line 95
    add-int/lit8 v12, v12, 0x1

    .line 96
    .line 97
    goto :goto_1

    .line 98
    :cond_4
    if-ne v10, v11, :cond_6

    .line 99
    .line 100
    :cond_5
    if-eq v6, v4, :cond_6

    .line 101
    .line 102
    add-int/lit8 v6, v6, 0x1

    .line 103
    .line 104
    goto :goto_0

    .line 105
    :cond_6
    const-string v0, "]"

    .line 106
    .line 107
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/CharSequence;)Ljava/lang/StringBuilder;

    .line 108
    .line 109
    .line 110
    :goto_3
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 111
    .line 112
    .line 113
    move-result-object v0

    .line 114
    return-object v0
.end method
