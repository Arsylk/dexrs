.class public final Lh6;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public final a:Lf6;

.field public b:[I

.field public c:[Ljava/lang/Object;

.field public d:Ljava/util/ArrayList;

.field public e:Ljava/util/HashMap;

.field public f:Lo3;

.field public g:I

.field public h:I

.field public i:I

.field public j:I

.field public k:I

.field public l:I

.field public m:I

.field public n:I

.field public o:I

.field public final p:Ll2;

.field public final q:Ll2;

.field public final r:Ll2;

.field public s:Lo3;

.field public t:I

.field public u:I

.field public v:I

.field public w:Z

.field public x:Lm5;


# direct methods
.method public constructor <init>(Lf6;)V
    .registers 5

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lh6;->a:Lf6;

    .line 5
    .line 6
    iget-object v0, p1, Lf6;->a:[I

    .line 7
    .line 8
    iput-object v0, p0, Lh6;->b:[I

    .line 9
    .line 10
    iget-object v1, p1, Lf6;->c:[Ljava/lang/Object;

    .line 11
    .line 12
    iput-object v1, p0, Lh6;->c:[Ljava/lang/Object;

    .line 13
    .line 14
    iget-object v2, p1, Lf6;->h:Ljava/util/ArrayList;

    .line 15
    .line 16
    iput-object v2, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 17
    .line 18
    iget-object v2, p1, Lf6;->i:Ljava/util/HashMap;

    .line 19
    .line 20
    iput-object v2, p0, Lh6;->e:Ljava/util/HashMap;

    .line 21
    .line 22
    iget-object v2, p1, Lf6;->j:Lo3;

    .line 23
    .line 24
    iput-object v2, p0, Lh6;->f:Lo3;

    .line 25
    .line 26
    iget v2, p1, Lf6;->b:I

    .line 27
    .line 28
    iput v2, p0, Lh6;->g:I

    .line 29
    .line 30
    array-length v0, v0

    .line 31
    div-int/lit8 v0, v0, 0x5

    .line 32
    .line 33
    sub-int/2addr v0, v2

    .line 34
    iput v0, p0, Lh6;->h:I

    .line 35
    .line 36
    iget p1, p1, Lf6;->d:I

    .line 37
    .line 38
    iput p1, p0, Lh6;->k:I

    .line 39
    .line 40
    array-length v0, v1

    .line 41
    sub-int/2addr v0, p1

    .line 42
    iput v0, p0, Lh6;->l:I

    .line 43
    .line 44
    iput v2, p0, Lh6;->m:I

    .line 45
    .line 46
    new-instance p1, Ll2;

    .line 47
    .line 48
    invoke-direct {p1}, Ll2;-><init>()V

    .line 49
    .line 50
    .line 51
    iput-object p1, p0, Lh6;->p:Ll2;

    .line 52
    .line 53
    new-instance p1, Ll2;

    .line 54
    .line 55
    invoke-direct {p1}, Ll2;-><init>()V

    .line 56
    .line 57
    .line 58
    iput-object p1, p0, Lh6;->q:Ll2;

    .line 59
    .line 60
    new-instance p1, Ll2;

    .line 61
    .line 62
    invoke-direct {p1}, Ll2;-><init>()V

    .line 63
    .line 64
    .line 65
    iput-object p1, p0, Lh6;->r:Ll2;

    .line 66
    .line 67
    iput v2, p0, Lh6;->u:I

    .line 68
    .line 69
    const/4 p1, -0x1

    .line 70
    iput p1, p0, Lh6;->v:I

    .line 71
    .line 72
    return-void
.end method

.method public static h(IIII)I
    .registers 4

    .line 1
    if-le p0, p1, :cond_0

    .line 2
    .line 3
    sub-int/2addr p3, p2

    .line 4
    sub-int/2addr p3, p0

    .line 5
    add-int/lit8 p3, p3, 0x1

    .line 6
    .line 7
    neg-int p0, p3

    .line 8
    :cond_0
    return p0
.end method


# virtual methods
.method public final A(II)Z
    .registers 11

    .line 1
    const/4 v0, 0x0

    .line 2
    if-lez p2, :cond_9

    .line 3
    .line 4
    iget-object v1, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 5
    .line 6
    invoke-virtual {p0, p1}, Lh6;->v(I)V

    .line 7
    .line 8
    .line 9
    invoke-virtual {v1}, Ljava/util/ArrayList;->isEmpty()Z

    .line 10
    .line 11
    .line 12
    move-result v1

    .line 13
    if-nez v1, :cond_6

    .line 14
    .line 15
    iget-object v1, p0, Lh6;->e:Ljava/util/HashMap;

    .line 16
    .line 17
    iget v2, p0, Lh6;->h:I

    .line 18
    .line 19
    add-int v3, p1, p2

    .line 20
    .line 21
    invoke-virtual {p0}, Lh6;->m()I

    .line 22
    .line 23
    .line 24
    move-result v4

    .line 25
    sub-int/2addr v4, v2

    .line 26
    iget-object v2, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 27
    .line 28
    invoke-static {v2, v3, v4}, Lf;->j(Ljava/util/ArrayList;II)I

    .line 29
    .line 30
    .line 31
    move-result v2

    .line 32
    iget-object v4, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 33
    .line 34
    invoke-virtual {v4}, Ljava/util/ArrayList;->size()I

    .line 35
    .line 36
    .line 37
    move-result v4

    .line 38
    if-lt v2, v4, :cond_0

    .line 39
    .line 40
    add-int/lit8 v2, v2, -0x1

    .line 41
    .line 42
    :cond_0
    add-int/lit8 v4, v2, 0x1

    .line 43
    .line 44
    move v5, v0

    .line 45
    :goto_0
    if-ltz v2, :cond_4

    .line 46
    .line 47
    iget-object v6, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 48
    .line 49
    invoke-virtual {v6, v2}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 50
    .line 51
    .line 52
    move-result-object v6

    .line 53
    check-cast v6, Le;

    .line 54
    .line 55
    invoke-virtual {p0, v6}, Lh6;->c(Le;)I

    .line 56
    .line 57
    .line 58
    move-result v7

    .line 59
    if-lt v7, p1, :cond_4

    .line 60
    .line 61
    if-ge v7, v3, :cond_3

    .line 62
    .line 63
    const/high16 v4, -0x80000000

    .line 64
    .line 65
    iput v4, v6, Le;->a:I

    .line 66
    .line 67
    if-eqz v1, :cond_1

    .line 68
    .line 69
    invoke-virtual {v1, v6}, Ljava/util/HashMap;->remove(Ljava/lang/Object;)Ljava/lang/Object;

    .line 70
    .line 71
    .line 72
    move-result-object v4

    .line 73
    check-cast v4, Ld2;

    .line 74
    .line 75
    :cond_1
    if-nez v5, :cond_2

    .line 76
    .line 77
    add-int/lit8 v5, v2, 0x1

    .line 78
    .line 79
    :cond_2
    move v4, v2

    .line 80
    :cond_3
    add-int/lit8 v2, v2, -0x1

    .line 81
    .line 82
    goto :goto_0

    .line 83
    :cond_4
    if-ge v4, v5, :cond_5

    .line 84
    .line 85
    const/4 v0, 0x1

    .line 86
    :cond_5
    if-eqz v0, :cond_6

    .line 87
    .line 88
    iget-object v1, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 89
    .line 90
    invoke-virtual {v1, v4, v5}, Ljava/util/ArrayList;->subList(II)Ljava/util/List;

    .line 91
    .line 92
    .line 93
    move-result-object v1

    .line 94
    invoke-interface {v1}, Ljava/util/List;->clear()V

    .line 95
    .line 96
    .line 97
    :cond_6
    iput p1, p0, Lh6;->g:I

    .line 98
    .line 99
    iget v1, p0, Lh6;->h:I

    .line 100
    .line 101
    add-int/2addr v1, p2

    .line 102
    iput v1, p0, Lh6;->h:I

    .line 103
    .line 104
    iget v1, p0, Lh6;->m:I

    .line 105
    .line 106
    if-le v1, p1, :cond_7

    .line 107
    .line 108
    sub-int/2addr v1, p2

    .line 109
    invoke-static {p1, v1}, Ljava/lang/Math;->max(II)I

    .line 110
    .line 111
    .line 112
    move-result p1

    .line 113
    iput p1, p0, Lh6;->m:I

    .line 114
    .line 115
    :cond_7
    iget p1, p0, Lh6;->u:I

    .line 116
    .line 117
    iget v1, p0, Lh6;->g:I

    .line 118
    .line 119
    if-lt p1, v1, :cond_8

    .line 120
    .line 121
    sub-int/2addr p1, p2

    .line 122
    iput p1, p0, Lh6;->u:I

    .line 123
    .line 124
    :cond_8
    iget p1, p0, Lh6;->v:I

    .line 125
    .line 126
    if-ltz p1, :cond_9

    .line 127
    .line 128
    iget-object p2, p0, Lh6;->b:[I

    .line 129
    .line 130
    invoke-virtual {p0, p1}, Lh6;->p(I)I

    .line 131
    .line 132
    .line 133
    move-result v1

    .line 134
    invoke-static {p2, v1}, Lf;->b([II)Z

    .line 135
    .line 136
    .line 137
    move-result p2

    .line 138
    if-eqz p2, :cond_9

    .line 139
    .line 140
    invoke-virtual {p0, p1}, Lh6;->I(I)V

    .line 141
    .line 142
    .line 143
    :cond_9
    return v0
.end method

.method public final B(III)V
    .registers 6

    .line 1
    if-lez p2, :cond_0

    .line 2
    .line 3
    iget v0, p0, Lh6;->l:I

    .line 4
    .line 5
    add-int v1, p1, p2

    .line 6
    .line 7
    invoke-virtual {p0, v1, p3}, Lh6;->w(II)V

    .line 8
    .line 9
    .line 10
    iput p1, p0, Lh6;->k:I

    .line 11
    .line 12
    add-int/2addr v0, p2

    .line 13
    iput v0, p0, Lh6;->l:I

    .line 14
    .line 15
    iget-object p3, p0, Lh6;->c:[Ljava/lang/Object;

    .line 16
    .line 17
    const/4 v0, 0x0

    .line 18
    invoke-static {p3, p1, v1, v0}, Ljava/util/Arrays;->fill([Ljava/lang/Object;IILjava/lang/Object;)V

    .line 19
    .line 20
    .line 21
    iget p3, p0, Lh6;->j:I

    .line 22
    .line 23
    if-lt p3, p1, :cond_0

    .line 24
    .line 25
    sub-int/2addr p3, p2

    .line 26
    iput p3, p0, Lh6;->j:I

    .line 27
    .line 28
    :cond_0
    return-void
.end method

.method public final C()V
    .registers 3

    .line 1
    iget v0, p0, Lh6;->u:I

    .line 2
    .line 3
    iput v0, p0, Lh6;->t:I

    .line 4
    .line 5
    iget-object v1, p0, Lh6;->b:[I

    .line 6
    .line 7
    invoke-virtual {p0, v0}, Lh6;->p(I)I

    .line 8
    .line 9
    .line 10
    move-result v0

    .line 11
    invoke-virtual {p0, v1, v0}, Lh6;->f([II)I

    .line 12
    .line 13
    .line 14
    move-result v0

    .line 15
    iput v0, p0, Lh6;->i:I

    .line 16
    .line 17
    return-void
.end method

.method public final D([II)I
    .registers 4

    .line 1
    invoke-virtual {p0}, Lh6;->m()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-lt p2, v0, :cond_0

    .line 6
    .line 7
    iget-object p1, p0, Lh6;->c:[Ljava/lang/Object;

    .line 8
    .line 9
    array-length p1, p1

    .line 10
    iget p0, p0, Lh6;->l:I

    .line 11
    .line 12
    sub-int/2addr p1, p0

    .line 13
    return p1

    .line 14
    :cond_0
    invoke-static {p1, p2}, Lf;->n([II)I

    .line 15
    .line 16
    .line 17
    move-result p1

    .line 18
    iget p2, p0, Lh6;->l:I

    .line 19
    .line 20
    iget-object p0, p0, Lh6;->c:[Ljava/lang/Object;

    .line 21
    .line 22
    array-length p0, p0

    .line 23
    if-gez p1, :cond_1

    .line 24
    .line 25
    sub-int/2addr p0, p2

    .line 26
    add-int/2addr p0, p1

    .line 27
    add-int/lit8 p0, p0, 0x1

    .line 28
    .line 29
    return p0

    .line 30
    :cond_1
    return p1
.end method

.method public final E()V
    .registers 3

    .line 1
    iget v0, p0, Lh6;->n:I

    .line 2
    .line 3
    if-nez v0, :cond_0

    .line 4
    .line 5
    sget-object v0, Lt0;->a:Ld1;

    .line 6
    .line 7
    const/4 v1, 0x0

    .line 8
    invoke-virtual {p0, v1, v0, v1, v0}, Lh6;->F(ILjava/lang/Object;ZLjava/lang/Object;)V

    .line 9
    .line 10
    .line 11
    return-void

    .line 12
    :cond_0
    const-string p0, "Key must be supplied when inserting"

    .line 13
    .line 14
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 15
    .line 16
    .line 17
    const/4 p0, 0x0

    .line 18
    throw p0
.end method

.method public final F(ILjava/lang/Object;ZLjava/lang/Object;)V
    .registers 22

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p2

    .line 4
    .line 5
    move-object/from16 v2, p4

    .line 6
    .line 7
    iget v3, v0, Lh6;->v:I

    .line 8
    .line 9
    iget v4, v0, Lh6;->n:I

    .line 10
    .line 11
    const/4 v5, 0x0

    .line 12
    const/4 v6, 0x1

    .line 13
    if-lez v4, :cond_0

    .line 14
    .line 15
    move v4, v6

    .line 16
    goto :goto_0

    .line 17
    :cond_0
    move v4, v5

    .line 18
    :goto_0
    iget-object v7, v0, Lh6;->r:Ll2;

    .line 19
    .line 20
    iget v8, v0, Lh6;->o:I

    .line 21
    .line 22
    invoke-virtual {v7, v8}, Ll2;->c(I)V

    .line 23
    .line 24
    .line 25
    const/4 v7, 0x0

    .line 26
    sget-object v8, Lt0;->a:Ld1;

    .line 27
    .line 28
    if-eqz v4, :cond_d

    .line 29
    .line 30
    iget v4, v0, Lh6;->t:I

    .line 31
    .line 32
    iget-object v9, v0, Lh6;->b:[I

    .line 33
    .line 34
    invoke-virtual {v0, v4}, Lh6;->p(I)I

    .line 35
    .line 36
    .line 37
    move-result v10

    .line 38
    invoke-virtual {v0, v9, v10}, Lh6;->f([II)I

    .line 39
    .line 40
    .line 41
    move-result v9

    .line 42
    invoke-virtual {v0, v6}, Lh6;->s(I)V

    .line 43
    .line 44
    .line 45
    iput v9, v0, Lh6;->i:I

    .line 46
    .line 47
    iput v9, v0, Lh6;->j:I

    .line 48
    .line 49
    invoke-virtual {v0, v4}, Lh6;->p(I)I

    .line 50
    .line 51
    .line 52
    move-result v10

    .line 53
    if-eq v1, v8, :cond_1

    .line 54
    .line 55
    move v11, v6

    .line 56
    goto :goto_1

    .line 57
    :cond_1
    move v11, v5

    .line 58
    :goto_1
    if-nez p3, :cond_2

    .line 59
    .line 60
    if-eq v2, v8, :cond_2

    .line 61
    .line 62
    move v8, v6

    .line 63
    goto :goto_2

    .line 64
    :cond_2
    move v8, v5

    .line 65
    :goto_2
    iget v12, v0, Lh6;->l:I

    .line 66
    .line 67
    iget v13, v0, Lh6;->k:I

    .line 68
    .line 69
    iget-object v14, v0, Lh6;->c:[Ljava/lang/Object;

    .line 70
    .line 71
    array-length v14, v14

    .line 72
    invoke-static {v9, v13, v12, v14}, Lh6;->h(IIII)I

    .line 73
    .line 74
    .line 75
    move-result v9

    .line 76
    if-ltz v9, :cond_3

    .line 77
    .line 78
    iget v12, v0, Lh6;->m:I

    .line 79
    .line 80
    if-ge v12, v4, :cond_3

    .line 81
    .line 82
    iget-object v12, v0, Lh6;->c:[Ljava/lang/Object;

    .line 83
    .line 84
    array-length v12, v12

    .line 85
    iget v13, v0, Lh6;->l:I

    .line 86
    .line 87
    sub-int/2addr v12, v13

    .line 88
    sub-int/2addr v12, v9

    .line 89
    add-int/2addr v12, v6

    .line 90
    neg-int v9, v12

    .line 91
    :cond_3
    iget-object v6, v0, Lh6;->b:[I

    .line 92
    .line 93
    iget v12, v0, Lh6;->v:I

    .line 94
    .line 95
    if-eqz p3, :cond_4

    .line 96
    .line 97
    const/high16 v13, 0x40000000    # 2.0f

    .line 98
    .line 99
    goto :goto_3

    .line 100
    :cond_4
    move v13, v5

    .line 101
    :goto_3
    if-eqz v11, :cond_5

    .line 102
    .line 103
    const/high16 v14, 0x20000000

    .line 104
    .line 105
    goto :goto_4

    .line 106
    :cond_5
    move v14, v5

    .line 107
    :goto_4
    if-eqz v8, :cond_6

    .line 108
    .line 109
    const/high16 v15, 0x10000000

    .line 110
    .line 111
    goto :goto_5

    .line 112
    :cond_6
    move v15, v5

    .line 113
    :goto_5
    mul-int/lit8 v10, v10, 0x5

    .line 114
    .line 115
    aput p1, v6, v10

    .line 116
    .line 117
    add-int/lit8 v16, v10, 0x1

    .line 118
    .line 119
    or-int/2addr v13, v14

    .line 120
    or-int/2addr v13, v15

    .line 121
    aput v13, v6, v16

    .line 122
    .line 123
    add-int/lit8 v13, v10, 0x2

    .line 124
    .line 125
    aput v12, v6, v13

    .line 126
    .line 127
    add-int/lit8 v12, v10, 0x3

    .line 128
    .line 129
    aput v5, v6, v12

    .line 130
    .line 131
    add-int/lit8 v10, v10, 0x4

    .line 132
    .line 133
    aput v9, v6, v10

    .line 134
    .line 135
    add-int v6, p3, v11

    .line 136
    .line 137
    add-int/2addr v6, v8

    .line 138
    if-lez v6, :cond_a

    .line 139
    .line 140
    invoke-virtual {v0, v6, v4}, Lh6;->t(II)V

    .line 141
    .line 142
    .line 143
    iget-object v6, v0, Lh6;->c:[Ljava/lang/Object;

    .line 144
    .line 145
    iget v9, v0, Lh6;->i:I

    .line 146
    .line 147
    if-eqz p3, :cond_7

    .line 148
    .line 149
    add-int/lit8 v10, v9, 0x1

    .line 150
    .line 151
    aput-object v2, v6, v9

    .line 152
    .line 153
    move v9, v10

    .line 154
    :cond_7
    if-eqz v11, :cond_8

    .line 155
    .line 156
    add-int/lit8 v10, v9, 0x1

    .line 157
    .line 158
    aput-object v1, v6, v9

    .line 159
    .line 160
    move v9, v10

    .line 161
    :cond_8
    if-eqz v8, :cond_9

    .line 162
    .line 163
    add-int/lit8 v1, v9, 0x1

    .line 164
    .line 165
    aput-object v2, v6, v9

    .line 166
    .line 167
    move v9, v1

    .line 168
    :cond_9
    iput v9, v0, Lh6;->i:I

    .line 169
    .line 170
    :cond_a
    iput v5, v0, Lh6;->o:I

    .line 171
    .line 172
    add-int/lit8 v1, v4, 0x1

    .line 173
    .line 174
    iput v4, v0, Lh6;->v:I

    .line 175
    .line 176
    iput v1, v0, Lh6;->t:I

    .line 177
    .line 178
    if-ltz v3, :cond_11

    .line 179
    .line 180
    iget-object v2, v0, Lh6;->e:Ljava/util/HashMap;

    .line 181
    .line 182
    if-eqz v2, :cond_b

    .line 183
    .line 184
    invoke-virtual {v0, v3}, Lh6;->G(I)Le;

    .line 185
    .line 186
    .line 187
    move-result-object v3

    .line 188
    if-eqz v3, :cond_b

    .line 189
    .line 190
    invoke-virtual {v2, v3}, Ljava/util/HashMap;->get(Ljava/lang/Object;)Ljava/lang/Object;

    .line 191
    .line 192
    .line 193
    move-result-object v2

    .line 194
    move-object v7, v2

    .line 195
    check-cast v7, Ld2;

    .line 196
    .line 197
    :cond_b
    if-eqz v7, :cond_11

    .line 198
    .line 199
    invoke-virtual {v7}, Ld2;->b()Ld2;

    .line 200
    .line 201
    .line 202
    move-result-object v2

    .line 203
    invoke-virtual {v0, v4}, Lh6;->b(I)Le;

    .line 204
    .line 205
    .line 206
    move-result-object v3

    .line 207
    iget-object v4, v2, Ld2;->a:Ljava/util/ArrayList;

    .line 208
    .line 209
    if-nez v4, :cond_c

    .line 210
    .line 211
    new-instance v4, Ljava/util/ArrayList;

    .line 212
    .line 213
    invoke-direct {v4}, Ljava/util/ArrayList;-><init>()V

    .line 214
    .line 215
    .line 216
    :cond_c
    iput-object v4, v2, Ld2;->a:Ljava/util/ArrayList;

    .line 217
    .line 218
    invoke-virtual {v4, v3}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 219
    .line 220
    .line 221
    goto/16 :goto_7

    .line 222
    .line 223
    :cond_d
    iget-object v1, v0, Lh6;->p:Ll2;

    .line 224
    .line 225
    invoke-virtual {v1, v3}, Ll2;->c(I)V

    .line 226
    .line 227
    .line 228
    invoke-virtual {v0}, Lh6;->m()I

    .line 229
    .line 230
    .line 231
    move-result v1

    .line 232
    iget v3, v0, Lh6;->h:I

    .line 233
    .line 234
    sub-int/2addr v1, v3

    .line 235
    iget v3, v0, Lh6;->u:I

    .line 236
    .line 237
    sub-int/2addr v1, v3

    .line 238
    iget-object v3, v0, Lh6;->q:Ll2;

    .line 239
    .line 240
    invoke-virtual {v3, v1}, Ll2;->c(I)V

    .line 241
    .line 242
    .line 243
    iget v1, v0, Lh6;->t:I

    .line 244
    .line 245
    invoke-virtual {v0, v1}, Lh6;->p(I)I

    .line 246
    .line 247
    .line 248
    move-result v3

    .line 249
    invoke-virtual {v2, v8}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 250
    .line 251
    .line 252
    move-result v4

    .line 253
    if-nez v4, :cond_10

    .line 254
    .line 255
    if-eqz p3, :cond_f

    .line 256
    .line 257
    iget v4, v0, Lh6;->t:I

    .line 258
    .line 259
    invoke-virtual {v0, v4}, Lh6;->p(I)I

    .line 260
    .line 261
    .line 262
    move-result v5

    .line 263
    iget-object v8, v0, Lh6;->b:[I

    .line 264
    .line 265
    array-length v9, v8

    .line 266
    if-ge v5, v9, :cond_e

    .line 267
    .line 268
    invoke-static {v8, v5}, Lf;->i([II)Z

    .line 269
    .line 270
    .line 271
    move-result v8

    .line 272
    if-eqz v8, :cond_e

    .line 273
    .line 274
    iget-object v4, v0, Lh6;->c:[Ljava/lang/Object;

    .line 275
    .line 276
    iget-object v7, v0, Lh6;->b:[I

    .line 277
    .line 278
    invoke-virtual {v0, v7, v5}, Lh6;->f([II)I

    .line 279
    .line 280
    .line 281
    move-result v5

    .line 282
    invoke-virtual {v0, v5}, Lh6;->g(I)I

    .line 283
    .line 284
    .line 285
    move-result v5

    .line 286
    aput-object v2, v4, v5

    .line 287
    .line 288
    goto :goto_6

    .line 289
    :cond_e
    new-instance v0, Ljava/lang/StringBuilder;

    .line 290
    .line 291
    const-string v1, "Updating the node of a group at "

    .line 292
    .line 293
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 294
    .line 295
    .line 296
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 297
    .line 298
    .line 299
    const-string v1, " that was not created with as a node group"

    .line 300
    .line 301
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 302
    .line 303
    .line 304
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 305
    .line 306
    .line 307
    move-result-object v0

    .line 308
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    .line 309
    .line 310
    .line 311
    throw v7

    .line 312
    :cond_f
    invoke-virtual {v0, v2}, Lh6;->H(Ljava/lang/Object;)V

    .line 313
    .line 314
    .line 315
    :cond_10
    :goto_6
    iget-object v2, v0, Lh6;->b:[I

    .line 316
    .line 317
    invoke-virtual {v0, v2, v3}, Lh6;->D([II)I

    .line 318
    .line 319
    .line 320
    move-result v2

    .line 321
    iput v2, v0, Lh6;->i:I

    .line 322
    .line 323
    iget-object v2, v0, Lh6;->b:[I

    .line 324
    .line 325
    iget v4, v0, Lh6;->t:I

    .line 326
    .line 327
    add-int/2addr v4, v6

    .line 328
    invoke-virtual {v0, v4}, Lh6;->p(I)I

    .line 329
    .line 330
    .line 331
    move-result v4

    .line 332
    invoke-virtual {v0, v2, v4}, Lh6;->f([II)I

    .line 333
    .line 334
    .line 335
    move-result v2

    .line 336
    iput v2, v0, Lh6;->j:I

    .line 337
    .line 338
    iget-object v2, v0, Lh6;->b:[I

    .line 339
    .line 340
    invoke-static {v2, v3}, Lf;->k([II)I

    .line 341
    .line 342
    .line 343
    move-result v2

    .line 344
    iput v2, v0, Lh6;->o:I

    .line 345
    .line 346
    iput v1, v0, Lh6;->v:I

    .line 347
    .line 348
    add-int/lit8 v2, v1, 0x1

    .line 349
    .line 350
    iput v2, v0, Lh6;->t:I

    .line 351
    .line 352
    iget-object v2, v0, Lh6;->b:[I

    .line 353
    .line 354
    mul-int/lit8 v3, v3, 0x5

    .line 355
    .line 356
    add-int/lit8 v3, v3, 0x3

    .line 357
    .line 358
    aget v2, v2, v3

    .line 359
    .line 360
    add-int/2addr v1, v2

    .line 361
    :cond_11
    :goto_7
    iput v1, v0, Lh6;->u:I

    .line 362
    .line 363
    return-void
.end method

.method public final G(I)Le;
    .registers 4

    .line 1
    const/4 v0, 0x0

    .line 2
    if-ltz p1, :cond_0

    .line 3
    .line 4
    invoke-virtual {p0}, Lh6;->o()I

    .line 5
    .line 6
    .line 7
    move-result v1

    .line 8
    if-ge p1, v1, :cond_0

    .line 9
    .line 10
    iget-object v1, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 11
    .line 12
    invoke-virtual {p0}, Lh6;->o()I

    .line 13
    .line 14
    .line 15
    move-result p0

    .line 16
    invoke-static {v1, p1, p0}, Lf;->m(Ljava/util/ArrayList;II)I

    .line 17
    .line 18
    .line 19
    move-result p0

    .line 20
    if-ltz p0, :cond_0

    .line 21
    .line 22
    invoke-virtual {v1, p0}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 23
    .line 24
    .line 25
    move-result-object p0

    .line 26
    check-cast p0, Le;

    .line 27
    .line 28
    return-object p0

    .line 29
    :cond_0
    return-object v0
.end method

.method public final H(Ljava/lang/Object;)V
    .registers 7

    .line 1
    iget v0, p0, Lh6;->t:I

    .line 2
    .line 3
    invoke-virtual {p0, v0}, Lh6;->p(I)I

    .line 4
    .line 5
    .line 6
    move-result v0

    .line 7
    iget-object v1, p0, Lh6;->b:[I

    .line 8
    .line 9
    invoke-static {v1, v0}, Lf;->f([II)Z

    .line 10
    .line 11
    .line 12
    move-result v1

    .line 13
    if-eqz v1, :cond_0

    .line 14
    .line 15
    iget-object v1, p0, Lh6;->c:[Ljava/lang/Object;

    .line 16
    .line 17
    iget-object v2, p0, Lh6;->b:[I

    .line 18
    .line 19
    invoke-virtual {p0, v2, v0}, Lh6;->f([II)I

    .line 20
    .line 21
    .line 22
    move-result v3

    .line 23
    mul-int/lit8 v0, v0, 0x5

    .line 24
    .line 25
    const/4 v4, 0x1

    .line 26
    add-int/2addr v0, v4

    .line 27
    aget v0, v2, v0

    .line 28
    .line 29
    shr-int/lit8 v0, v0, 0x1d

    .line 30
    .line 31
    const/4 v2, 0x2

    .line 32
    packed-switch v0, :pswitch_data_0

    .line 33
    .line 34
    .line 35
    const/4 v4, 0x3

    .line 36
    goto :goto_0

    .line 37
    :pswitch_0
    move v4, v2

    .line 38
    goto :goto_0

    .line 39
    :pswitch_1
    const/4 v4, 0x0

    .line 40
    :goto_0
    :pswitch_2
    add-int/2addr v4, v3

    .line 41
    invoke-virtual {p0, v4}, Lh6;->g(I)I

    .line 42
    .line 43
    .line 44
    move-result p0

    .line 45
    aput-object p1, v1, p0

    .line 46
    .line 47
    return-void

    .line 48
    :cond_0
    const-string p0, "Updating the data of a group that was not created with a data slot"

    .line 49
    .line 50
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 51
    .line 52
    .line 53
    const/4 p0, 0x0

    .line 54
    throw p0

    .line 55
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_2
        :pswitch_2
        :pswitch_0
        :pswitch_2
        :pswitch_0
        :pswitch_0
    .end packed-switch
.end method

.method public final I(I)V
    .registers 4

    .line 1
    if-ltz p1, :cond_1

    .line 2
    .line 3
    iget-object v0, p0, Lh6;->x:Lm5;

    .line 4
    .line 5
    if-nez v0, :cond_0

    .line 6
    .line 7
    new-instance v0, Lm5;

    .line 8
    .line 9
    const/4 v1, 0x0

    .line 10
    invoke-direct {v0, v1}, Lm5;-><init>(B)V

    .line 11
    .line 12
    .line 13
    iput-object v0, p0, Lh6;->x:Lm5;

    .line 14
    .line 15
    :cond_0
    invoke-virtual {v0, p1}, Lm5;->a(I)V

    .line 16
    .line 17
    .line 18
    :cond_1
    return-void
.end method

.method public final a(I)V
    .registers 4

    .line 1
    const/4 v0, 0x0

    .line 2
    if-ltz p1, :cond_3

    .line 3
    .line 4
    iget v1, p0, Lh6;->n:I

    .line 5
    .line 6
    if-gtz v1, :cond_2

    .line 7
    .line 8
    if-nez p1, :cond_0

    .line 9
    .line 10
    return-void

    .line 11
    :cond_0
    iget v1, p0, Lh6;->t:I

    .line 12
    .line 13
    add-int/2addr v1, p1

    .line 14
    iget p1, p0, Lh6;->v:I

    .line 15
    .line 16
    if-lt v1, p1, :cond_1

    .line 17
    .line 18
    iget p1, p0, Lh6;->u:I

    .line 19
    .line 20
    if-gt v1, p1, :cond_1

    .line 21
    .line 22
    iput v1, p0, Lh6;->t:I

    .line 23
    .line 24
    iget-object p1, p0, Lh6;->b:[I

    .line 25
    .line 26
    invoke-virtual {p0, v1}, Lh6;->p(I)I

    .line 27
    .line 28
    .line 29
    move-result v0

    .line 30
    invoke-virtual {p0, p1, v0}, Lh6;->f([II)I

    .line 31
    .line 32
    .line 33
    move-result p1

    .line 34
    iput p1, p0, Lh6;->i:I

    .line 35
    .line 36
    iput p1, p0, Lh6;->j:I

    .line 37
    .line 38
    return-void

    .line 39
    :cond_1
    new-instance p1, Ljava/lang/StringBuilder;

    .line 40
    .line 41
    const-string v1, "Cannot seek outside the current group ("

    .line 42
    .line 43
    invoke-direct {p1, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 44
    .line 45
    .line 46
    iget v1, p0, Lh6;->v:I

    .line 47
    .line 48
    invoke-virtual {p1, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 49
    .line 50
    .line 51
    const/16 v1, 0x2d

    .line 52
    .line 53
    invoke-virtual {p1, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 54
    .line 55
    .line 56
    iget p0, p0, Lh6;->u:I

    .line 57
    .line 58
    invoke-virtual {p1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 59
    .line 60
    .line 61
    const/16 p0, 0x29

    .line 62
    .line 63
    invoke-virtual {p1, p0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 64
    .line 65
    .line 66
    invoke-virtual {p1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 67
    .line 68
    .line 69
    move-result-object p0

    .line 70
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 71
    .line 72
    .line 73
    throw v0

    .line 74
    :cond_2
    const-string p0, "Cannot call seek() while inserting"

    .line 75
    .line 76
    invoke-static {p0}, Lf;->p(Ljava/lang/String;)V

    .line 77
    .line 78
    .line 79
    throw v0

    .line 80
    :cond_3
    const-string p0, "Cannot seek backwards"

    .line 81
    .line 82
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 83
    .line 84
    .line 85
    throw v0
.end method

.method public final b(I)Le;
    .registers 6

    .line 1
    iget-object v0, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 2
    .line 3
    invoke-virtual {p0}, Lh6;->o()I

    .line 4
    .line 5
    .line 6
    move-result v1

    .line 7
    invoke-static {v0, p1, v1}, Lf;->m(Ljava/util/ArrayList;II)I

    .line 8
    .line 9
    .line 10
    move-result v1

    .line 11
    if-gez v1, :cond_1

    .line 12
    .line 13
    new-instance v2, Le;

    .line 14
    .line 15
    iget v3, p0, Lh6;->g:I

    .line 16
    .line 17
    if-le p1, v3, :cond_0

    .line 18
    .line 19
    invoke-virtual {p0}, Lh6;->o()I

    .line 20
    .line 21
    .line 22
    move-result p0

    .line 23
    sub-int/2addr p0, p1

    .line 24
    neg-int p1, p0

    .line 25
    :cond_0
    invoke-direct {v2, p1}, Le;-><init>(I)V

    .line 26
    .line 27
    .line 28
    add-int/lit8 v1, v1, 0x1

    .line 29
    .line 30
    neg-int p0, v1

    .line 31
    invoke-virtual {v0, p0, v2}, Ljava/util/ArrayList;->add(ILjava/lang/Object;)V

    .line 32
    .line 33
    .line 34
    return-object v2

    .line 35
    :cond_1
    invoke-virtual {v0, v1}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 36
    .line 37
    .line 38
    move-result-object p0

    .line 39
    check-cast p0, Le;

    .line 40
    .line 41
    return-object p0
.end method

.method public final c(Le;)I
    .registers 2

    .line 1
    iget p1, p1, Le;->a:I

    .line 2
    .line 3
    if-gez p1, :cond_0

    .line 4
    .line 5
    invoke-virtual {p0}, Lh6;->o()I

    .line 6
    .line 7
    .line 8
    move-result p0

    .line 9
    add-int/2addr p0, p1

    .line 10
    return p0

    .line 11
    :cond_0
    return p1
.end method

.method public final d()V
    .registers 3

    .line 1
    iget v0, p0, Lh6;->n:I

    .line 2
    .line 3
    add-int/lit8 v1, v0, 0x1

    .line 4
    .line 5
    iput v1, p0, Lh6;->n:I

    .line 6
    .line 7
    if-nez v0, :cond_0

    .line 8
    .line 9
    invoke-virtual {p0}, Lh6;->m()I

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    iget v1, p0, Lh6;->h:I

    .line 14
    .line 15
    sub-int/2addr v0, v1

    .line 16
    iget v1, p0, Lh6;->u:I

    .line 17
    .line 18
    sub-int/2addr v0, v1

    .line 19
    iget-object p0, p0, Lh6;->q:Ll2;

    .line 20
    .line 21
    invoke-virtual {p0, v0}, Ll2;->c(I)V

    .line 22
    .line 23
    .line 24
    :cond_0
    return-void
.end method

.method public final e(Z)V
    .registers 11

    .line 1
    const/4 v0, 0x1

    .line 2
    iput-boolean v0, p0, Lh6;->w:Z

    .line 3
    .line 4
    const/4 v1, 0x0

    .line 5
    const/4 v2, 0x0

    .line 6
    if-eqz p1, :cond_4

    .line 7
    .line 8
    iget-object p1, p0, Lh6;->p:Ll2;

    .line 9
    .line 10
    iget p1, p1, Ll2;->b:I

    .line 11
    .line 12
    if-nez p1, :cond_4

    .line 13
    .line 14
    invoke-virtual {p0}, Lh6;->o()I

    .line 15
    .line 16
    .line 17
    move-result p1

    .line 18
    invoke-virtual {p0, p1}, Lh6;->v(I)V

    .line 19
    .line 20
    .line 21
    iget-object p1, p0, Lh6;->c:[Ljava/lang/Object;

    .line 22
    .line 23
    array-length p1, p1

    .line 24
    iget v3, p0, Lh6;->l:I

    .line 25
    .line 26
    sub-int/2addr p1, v3

    .line 27
    iget v3, p0, Lh6;->g:I

    .line 28
    .line 29
    invoke-virtual {p0, p1, v3}, Lh6;->w(II)V

    .line 30
    .line 31
    .line 32
    iget p1, p0, Lh6;->k:I

    .line 33
    .line 34
    iget v3, p0, Lh6;->l:I

    .line 35
    .line 36
    add-int/2addr v3, p1

    .line 37
    iget-object v4, p0, Lh6;->c:[Ljava/lang/Object;

    .line 38
    .line 39
    invoke-static {v4, p1, v3, v2}, Ljava/util/Arrays;->fill([Ljava/lang/Object;IILjava/lang/Object;)V

    .line 40
    .line 41
    .line 42
    iget-object p1, p0, Lh6;->x:Lm5;

    .line 43
    .line 44
    if-eqz p1, :cond_4

    .line 45
    .line 46
    :cond_0
    :goto_0
    iget-object v3, p1, Lm5;->a:Ljava/util/ArrayList;

    .line 47
    .line 48
    invoke-virtual {v3}, Ljava/util/ArrayList;->isEmpty()Z

    .line 49
    .line 50
    .line 51
    move-result v3

    .line 52
    if-nez v3, :cond_4

    .line 53
    .line 54
    invoke-virtual {p1}, Lm5;->b()I

    .line 55
    .line 56
    .line 57
    move-result v3

    .line 58
    invoke-virtual {p0, v3}, Lh6;->p(I)I

    .line 59
    .line 60
    .line 61
    move-result v4

    .line 62
    add-int/lit8 v5, v3, 0x1

    .line 63
    .line 64
    invoke-virtual {p0, v3}, Lh6;->q(I)I

    .line 65
    .line 66
    .line 67
    move-result v6

    .line 68
    add-int/2addr v6, v3

    .line 69
    :goto_1
    if-ge v5, v6, :cond_2

    .line 70
    .line 71
    iget-object v7, p0, Lh6;->b:[I

    .line 72
    .line 73
    invoke-virtual {p0, v5}, Lh6;->p(I)I

    .line 74
    .line 75
    .line 76
    move-result v8

    .line 77
    mul-int/lit8 v8, v8, 0x5

    .line 78
    .line 79
    add-int/2addr v8, v0

    .line 80
    aget v7, v7, v8

    .line 81
    .line 82
    const/high16 v8, 0xc000000

    .line 83
    .line 84
    and-int/2addr v7, v8

    .line 85
    if-eqz v7, :cond_1

    .line 86
    .line 87
    move v5, v0

    .line 88
    goto :goto_2

    .line 89
    :cond_1
    invoke-virtual {p0, v5}, Lh6;->q(I)I

    .line 90
    .line 91
    .line 92
    move-result v7

    .line 93
    add-int/2addr v5, v7

    .line 94
    goto :goto_1

    .line 95
    :cond_2
    move v5, v1

    .line 96
    :goto_2
    iget-object v6, p0, Lh6;->b:[I

    .line 97
    .line 98
    invoke-static {v6, v4}, Lf;->b([II)Z

    .line 99
    .line 100
    .line 101
    move-result v6

    .line 102
    if-eq v6, v5, :cond_0

    .line 103
    .line 104
    iget-object v6, p0, Lh6;->b:[I

    .line 105
    .line 106
    mul-int/lit8 v4, v4, 0x5

    .line 107
    .line 108
    add-int/2addr v4, v0

    .line 109
    if-eqz v5, :cond_3

    .line 110
    .line 111
    aget v5, v6, v4

    .line 112
    .line 113
    const/high16 v7, 0x4000000

    .line 114
    .line 115
    or-int/2addr v5, v7

    .line 116
    aput v5, v6, v4

    .line 117
    .line 118
    goto :goto_3

    .line 119
    :cond_3
    aget v5, v6, v4

    .line 120
    .line 121
    const v7, -0x4000001

    .line 122
    .line 123
    .line 124
    and-int/2addr v5, v7

    .line 125
    aput v5, v6, v4

    .line 126
    .line 127
    :goto_3
    invoke-virtual {p0, v6, v3}, Lh6;->x([II)I

    .line 128
    .line 129
    .line 130
    move-result v3

    .line 131
    if-ltz v3, :cond_0

    .line 132
    .line 133
    invoke-virtual {p1, v3}, Lm5;->a(I)V

    .line 134
    .line 135
    .line 136
    goto :goto_0

    .line 137
    :cond_4
    iget-object p1, p0, Lh6;->b:[I

    .line 138
    .line 139
    iget v0, p0, Lh6;->g:I

    .line 140
    .line 141
    iget-object v3, p0, Lh6;->c:[Ljava/lang/Object;

    .line 142
    .line 143
    iget v4, p0, Lh6;->k:I

    .line 144
    .line 145
    iget-object v5, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 146
    .line 147
    iget-object v6, p0, Lh6;->e:Ljava/util/HashMap;

    .line 148
    .line 149
    iget-object v7, p0, Lh6;->f:Lo3;

    .line 150
    .line 151
    iget-object p0, p0, Lh6;->a:Lf6;

    .line 152
    .line 153
    iget-boolean v8, p0, Lf6;->f:Z

    .line 154
    .line 155
    if-eqz v8, :cond_5

    .line 156
    .line 157
    iput-boolean v1, p0, Lf6;->f:Z

    .line 158
    .line 159
    iput-object p1, p0, Lf6;->a:[I

    .line 160
    .line 161
    iput v0, p0, Lf6;->b:I

    .line 162
    .line 163
    iput-object v3, p0, Lf6;->c:[Ljava/lang/Object;

    .line 164
    .line 165
    iput v4, p0, Lf6;->d:I

    .line 166
    .line 167
    iput-object v5, p0, Lf6;->h:Ljava/util/ArrayList;

    .line 168
    .line 169
    iput-object v6, p0, Lf6;->i:Ljava/util/HashMap;

    .line 170
    .line 171
    iput-object v7, p0, Lf6;->j:Lo3;

    .line 172
    .line 173
    return-void

    .line 174
    :cond_5
    const-string p0, "Unexpected writer close()"

    .line 175
    .line 176
    invoke-static {p0}, Lf;->o(Ljava/lang/String;)V

    .line 177
    .line 178
    .line 179
    throw v2
.end method

.method public final f([II)I
    .registers 4

    .line 1
    invoke-virtual {p0}, Lh6;->m()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-lt p2, v0, :cond_0

    .line 6
    .line 7
    iget-object p1, p0, Lh6;->c:[Ljava/lang/Object;

    .line 8
    .line 9
    array-length p1, p1

    .line 10
    iget p0, p0, Lh6;->l:I

    .line 11
    .line 12
    sub-int/2addr p1, p0

    .line 13
    return p1

    .line 14
    :cond_0
    invoke-static {p1, p2}, Lf;->c([II)I

    .line 15
    .line 16
    .line 17
    move-result p1

    .line 18
    iget p2, p0, Lh6;->l:I

    .line 19
    .line 20
    iget-object p0, p0, Lh6;->c:[Ljava/lang/Object;

    .line 21
    .line 22
    array-length p0, p0

    .line 23
    if-gez p1, :cond_1

    .line 24
    .line 25
    sub-int/2addr p0, p2

    .line 26
    add-int/2addr p0, p1

    .line 27
    add-int/lit8 p0, p0, 0x1

    .line 28
    .line 29
    return p0

    .line 30
    :cond_1
    return p1
.end method

.method public final g(I)I
    .registers 3

    .line 1
    iget v0, p0, Lh6;->k:I

    .line 2
    .line 3
    if-ge p1, v0, :cond_0

    .line 4
    .line 5
    return p1

    .line 6
    :cond_0
    iget p0, p0, Lh6;->l:I

    .line 7
    .line 8
    add-int/2addr p1, p0

    .line 9
    return p1
.end method

.method public final i()V
    .registers 27

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget v1, v0, Lh6;->n:I

    .line 4
    .line 5
    if-lez v1, :cond_0

    .line 6
    .line 7
    const/4 v1, 0x1

    .line 8
    goto :goto_0

    .line 9
    :cond_0
    const/4 v1, 0x0

    .line 10
    :goto_0
    iget v4, v0, Lh6;->t:I

    .line 11
    .line 12
    iget v5, v0, Lh6;->u:I

    .line 13
    .line 14
    iget v6, v0, Lh6;->v:I

    .line 15
    .line 16
    invoke-virtual {v0, v6}, Lh6;->p(I)I

    .line 17
    .line 18
    .line 19
    move-result v7

    .line 20
    iget v8, v0, Lh6;->o:I

    .line 21
    .line 22
    sub-int v9, v4, v6

    .line 23
    .line 24
    iget-object v10, v0, Lh6;->b:[I

    .line 25
    .line 26
    invoke-static {v10, v7}, Lf;->i([II)Z

    .line 27
    .line 28
    .line 29
    move-result v10

    .line 30
    iget-object v11, v0, Lh6;->r:Ll2;

    .line 31
    .line 32
    if-eqz v1, :cond_a

    .line 33
    .line 34
    iget-object v1, v0, Lh6;->s:Lo3;

    .line 35
    .line 36
    if-eqz v1, :cond_6

    .line 37
    .line 38
    invoke-virtual {v1, v6}, Lo3;->b(I)Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object v4

    .line 42
    check-cast v4, Lr3;

    .line 43
    .line 44
    if-eqz v4, :cond_6

    .line 45
    .line 46
    iget-object v5, v4, Lr3;->a:[Ljava/lang/Object;

    .line 47
    .line 48
    iget v4, v4, Lr3;->b:I

    .line 49
    .line 50
    const/4 v13, 0x0

    .line 51
    :goto_1
    if-ge v13, v4, :cond_1

    .line 52
    .line 53
    aget-object v14, v5, v13

    .line 54
    .line 55
    invoke-virtual {v0, v14}, Lh6;->y(Ljava/lang/Object;)Ljava/lang/Object;

    .line 56
    .line 57
    .line 58
    add-int/lit8 v13, v13, 0x1

    .line 59
    .line 60
    goto :goto_1

    .line 61
    :cond_1
    invoke-static {v6}, Ljava/lang/Integer;->hashCode(I)I

    .line 62
    .line 63
    .line 64
    move-result v4

    .line 65
    const v5, -0x3361d2af    # -8.293031E7f

    .line 66
    .line 67
    .line 68
    mul-int/2addr v4, v5

    .line 69
    shl-int/lit8 v5, v4, 0x10

    .line 70
    .line 71
    xor-int/2addr v4, v5

    .line 72
    and-int/lit8 v5, v4, 0x7f

    .line 73
    .line 74
    iget v13, v1, Lo3;->d:I

    .line 75
    .line 76
    ushr-int/lit8 v4, v4, 0x7

    .line 77
    .line 78
    and-int/2addr v4, v13

    .line 79
    const/4 v14, 0x0

    .line 80
    :goto_2
    iget-object v15, v1, Lo3;->a:[J

    .line 81
    .line 82
    shr-int/lit8 v16, v4, 0x3

    .line 83
    .line 84
    and-int/lit8 v17, v4, 0x7

    .line 85
    .line 86
    const/16 v18, 0x1

    .line 87
    .line 88
    shl-int/lit8 v2, v17, 0x3

    .line 89
    .line 90
    aget-wide v19, v15, v16

    .line 91
    .line 92
    ushr-long v19, v19, v2

    .line 93
    .line 94
    add-int/lit8 v16, v16, 0x1

    .line 95
    .line 96
    aget-wide v16, v15, v16

    .line 97
    .line 98
    rsub-int/lit8 v15, v2, 0x40

    .line 99
    .line 100
    shl-long v16, v16, v15

    .line 101
    .line 102
    move/from16 v21, v4

    .line 103
    .line 104
    int-to-long v3, v2

    .line 105
    neg-long v2, v3

    .line 106
    const/16 v4, 0x3f

    .line 107
    .line 108
    shr-long/2addr v2, v4

    .line 109
    and-long v16, v16, v2

    .line 110
    .line 111
    or-long v2, v19, v16

    .line 112
    .line 113
    move v4, v13

    .line 114
    const/16 v16, 0x0

    .line 115
    .line 116
    int-to-long v12, v5

    .line 117
    const-wide v19, 0x101010101010101L

    .line 118
    .line 119
    .line 120
    .line 121
    .line 122
    mul-long v12, v12, v19

    .line 123
    .line 124
    xor-long/2addr v12, v2

    .line 125
    sub-long v19, v12, v19

    .line 126
    .line 127
    not-long v12, v12

    .line 128
    and-long v19, v19, v12

    .line 129
    .line 130
    const-wide v12, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 131
    .line 132
    .line 133
    .line 134
    .line 135
    and-long v19, v19, v12

    .line 136
    .line 137
    :goto_3
    const-wide/16 v22, 0x0

    .line 138
    .line 139
    cmp-long v17, v19, v22

    .line 140
    .line 141
    if-eqz v17, :cond_2

    .line 142
    .line 143
    invoke-static/range {v19 .. v20}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 144
    .line 145
    .line 146
    move-result v17

    .line 147
    shr-int/lit8 v17, v17, 0x3

    .line 148
    .line 149
    add-int v17, v21, v17

    .line 150
    .line 151
    and-int v17, v17, v4

    .line 152
    .line 153
    move-wide/from16 v24, v12

    .line 154
    .line 155
    iget-object v12, v1, Lo3;->b:[I

    .line 156
    .line 157
    aget v12, v12, v17

    .line 158
    .line 159
    if-eq v12, v6, :cond_3

    .line 160
    .line 161
    const-wide/16 v12, 0x1

    .line 162
    .line 163
    sub-long v12, v19, v12

    .line 164
    .line 165
    and-long v19, v19, v12

    .line 166
    .line 167
    move-wide/from16 v12, v24

    .line 168
    .line 169
    goto :goto_3

    .line 170
    :cond_2
    move-wide/from16 v24, v12

    .line 171
    .line 172
    not-long v12, v2

    .line 173
    const/16 v17, 0x6

    .line 174
    .line 175
    shl-long v12, v12, v17

    .line 176
    .line 177
    and-long/2addr v2, v12

    .line 178
    and-long v2, v2, v24

    .line 179
    .line 180
    cmp-long v2, v2, v22

    .line 181
    .line 182
    if-eqz v2, :cond_5

    .line 183
    .line 184
    const/16 v17, -0x1

    .line 185
    .line 186
    :cond_3
    if-ltz v17, :cond_4

    .line 187
    .line 188
    iget v2, v1, Lo3;->e:I

    .line 189
    .line 190
    add-int/lit8 v2, v2, -0x1

    .line 191
    .line 192
    iput v2, v1, Lo3;->e:I

    .line 193
    .line 194
    iget-object v2, v1, Lo3;->a:[J

    .line 195
    .line 196
    iget v3, v1, Lo3;->d:I

    .line 197
    .line 198
    shr-int/lit8 v4, v17, 0x3

    .line 199
    .line 200
    and-int/lit8 v5, v17, 0x7

    .line 201
    .line 202
    shl-int/lit8 v5, v5, 0x3

    .line 203
    .line 204
    aget-wide v12, v2, v4

    .line 205
    .line 206
    const-wide/16 v19, 0xff

    .line 207
    .line 208
    move-object v14, v2

    .line 209
    move/from16 v21, v3

    .line 210
    .line 211
    shl-long v2, v19, v5

    .line 212
    .line 213
    not-long v2, v2

    .line 214
    and-long/2addr v12, v2

    .line 215
    const-wide/16 v2, 0xfe

    .line 216
    .line 217
    shl-long/2addr v2, v5

    .line 218
    or-long/2addr v12, v2

    .line 219
    aput-wide v12, v14, v4

    .line 220
    .line 221
    add-int/lit8 v2, v17, -0x7

    .line 222
    .line 223
    and-int v2, v2, v21

    .line 224
    .line 225
    and-int/lit8 v3, v21, 0x7

    .line 226
    .line 227
    add-int/2addr v2, v3

    .line 228
    shr-int/lit8 v2, v2, 0x3

    .line 229
    .line 230
    aput-wide v12, v14, v2

    .line 231
    .line 232
    iget-object v1, v1, Lo3;->c:[Ljava/lang/Object;

    .line 233
    .line 234
    aget-object v2, v1, v17

    .line 235
    .line 236
    aput-object v16, v1, v17

    .line 237
    .line 238
    move-object v12, v2

    .line 239
    goto :goto_4

    .line 240
    :cond_4
    move-object/from16 v12, v16

    .line 241
    .line 242
    :goto_4
    check-cast v12, Lr3;

    .line 243
    .line 244
    goto :goto_5

    .line 245
    :cond_5
    add-int/lit8 v14, v14, 0x8

    .line 246
    .line 247
    add-int v2, v21, v14

    .line 248
    .line 249
    and-int/2addr v2, v4

    .line 250
    move v13, v4

    .line 251
    move v4, v2

    .line 252
    goto/16 :goto_2

    .line 253
    .line 254
    :cond_6
    const/16 v18, 0x1

    .line 255
    .line 256
    :goto_5
    iget-object v1, v0, Lh6;->b:[I

    .line 257
    .line 258
    invoke-static {v1, v7, v9}, Lf;->s([III)V

    .line 259
    .line 260
    .line 261
    iget-object v1, v0, Lh6;->b:[I

    .line 262
    .line 263
    invoke-static {v1, v7, v8}, Lf;->t([III)V

    .line 264
    .line 265
    .line 266
    invoke-virtual {v11}, Ll2;->b()I

    .line 267
    .line 268
    .line 269
    move-result v1

    .line 270
    if-eqz v10, :cond_7

    .line 271
    .line 272
    move/from16 v8, v18

    .line 273
    .line 274
    :cond_7
    add-int/2addr v1, v8

    .line 275
    iput v1, v0, Lh6;->o:I

    .line 276
    .line 277
    iget-object v1, v0, Lh6;->b:[I

    .line 278
    .line 279
    invoke-virtual {v0, v1, v6}, Lh6;->x([II)I

    .line 280
    .line 281
    .line 282
    move-result v1

    .line 283
    iput v1, v0, Lh6;->v:I

    .line 284
    .line 285
    if-gez v1, :cond_8

    .line 286
    .line 287
    invoke-virtual {v0}, Lh6;->o()I

    .line 288
    .line 289
    .line 290
    move-result v1

    .line 291
    goto :goto_6

    .line 292
    :cond_8
    add-int/lit8 v1, v1, 0x1

    .line 293
    .line 294
    invoke-virtual {v0, v1}, Lh6;->p(I)I

    .line 295
    .line 296
    .line 297
    move-result v1

    .line 298
    :goto_6
    if-gez v1, :cond_9

    .line 299
    .line 300
    const/4 v3, 0x0

    .line 301
    goto :goto_7

    .line 302
    :cond_9
    iget-object v2, v0, Lh6;->b:[I

    .line 303
    .line 304
    invoke-virtual {v0, v2, v1}, Lh6;->f([II)I

    .line 305
    .line 306
    .line 307
    move-result v3

    .line 308
    :goto_7
    iput v3, v0, Lh6;->i:I

    .line 309
    .line 310
    iput v3, v0, Lh6;->j:I

    .line 311
    .line 312
    return-void

    .line 313
    :cond_a
    const/16 v16, 0x0

    .line 314
    .line 315
    if-ne v4, v5, :cond_14

    .line 316
    .line 317
    iget-object v1, v0, Lh6;->b:[I

    .line 318
    .line 319
    mul-int/lit8 v2, v7, 0x5

    .line 320
    .line 321
    add-int/lit8 v2, v2, 0x3

    .line 322
    .line 323
    aget v2, v1, v2

    .line 324
    .line 325
    invoke-static {v1, v7}, Lf;->k([II)I

    .line 326
    .line 327
    .line 328
    move-result v1

    .line 329
    iget-object v3, v0, Lh6;->b:[I

    .line 330
    .line 331
    invoke-static {v3, v7, v9}, Lf;->s([III)V

    .line 332
    .line 333
    .line 334
    iget-object v3, v0, Lh6;->b:[I

    .line 335
    .line 336
    invoke-static {v3, v7, v8}, Lf;->t([III)V

    .line 337
    .line 338
    .line 339
    iget-object v3, v0, Lh6;->p:Ll2;

    .line 340
    .line 341
    invoke-virtual {v3}, Ll2;->b()I

    .line 342
    .line 343
    .line 344
    move-result v3

    .line 345
    invoke-virtual {v0}, Lh6;->m()I

    .line 346
    .line 347
    .line 348
    move-result v4

    .line 349
    iget v5, v0, Lh6;->h:I

    .line 350
    .line 351
    sub-int/2addr v4, v5

    .line 352
    iget-object v5, v0, Lh6;->q:Ll2;

    .line 353
    .line 354
    invoke-virtual {v5}, Ll2;->b()I

    .line 355
    .line 356
    .line 357
    move-result v5

    .line 358
    sub-int/2addr v4, v5

    .line 359
    iput v4, v0, Lh6;->u:I

    .line 360
    .line 361
    iput v3, v0, Lh6;->v:I

    .line 362
    .line 363
    iget-object v4, v0, Lh6;->b:[I

    .line 364
    .line 365
    invoke-virtual {v0, v4, v6}, Lh6;->x([II)I

    .line 366
    .line 367
    .line 368
    move-result v4

    .line 369
    invoke-virtual {v11}, Ll2;->b()I

    .line 370
    .line 371
    .line 372
    move-result v5

    .line 373
    iput v5, v0, Lh6;->o:I

    .line 374
    .line 375
    if-ne v4, v3, :cond_c

    .line 376
    .line 377
    if-eqz v10, :cond_b

    .line 378
    .line 379
    const/4 v3, 0x0

    .line 380
    goto :goto_8

    .line 381
    :cond_b
    sub-int v3, v8, v1

    .line 382
    .line 383
    :goto_8
    add-int/2addr v5, v3

    .line 384
    iput v5, v0, Lh6;->o:I

    .line 385
    .line 386
    return-void

    .line 387
    :cond_c
    sub-int/2addr v9, v2

    .line 388
    if-eqz v10, :cond_d

    .line 389
    .line 390
    const/4 v8, 0x0

    .line 391
    goto :goto_9

    .line 392
    :cond_d
    sub-int/2addr v8, v1

    .line 393
    :goto_9
    if-nez v9, :cond_e

    .line 394
    .line 395
    if-eqz v8, :cond_13

    .line 396
    .line 397
    :cond_e
    :goto_a
    if-eqz v4, :cond_13

    .line 398
    .line 399
    if-eq v4, v3, :cond_13

    .line 400
    .line 401
    if-nez v8, :cond_f

    .line 402
    .line 403
    if-eqz v9, :cond_13

    .line 404
    .line 405
    :cond_f
    invoke-virtual {v0, v4}, Lh6;->p(I)I

    .line 406
    .line 407
    .line 408
    move-result v1

    .line 409
    if-eqz v9, :cond_10

    .line 410
    .line 411
    iget-object v2, v0, Lh6;->b:[I

    .line 412
    .line 413
    mul-int/lit8 v5, v1, 0x5

    .line 414
    .line 415
    add-int/lit8 v5, v5, 0x3

    .line 416
    .line 417
    aget v5, v2, v5

    .line 418
    .line 419
    add-int/2addr v5, v9

    .line 420
    invoke-static {v2, v1, v5}, Lf;->s([III)V

    .line 421
    .line 422
    .line 423
    :cond_10
    if-eqz v8, :cond_11

    .line 424
    .line 425
    iget-object v2, v0, Lh6;->b:[I

    .line 426
    .line 427
    invoke-static {v2, v1}, Lf;->k([II)I

    .line 428
    .line 429
    .line 430
    move-result v5

    .line 431
    add-int/2addr v5, v8

    .line 432
    invoke-static {v2, v1, v5}, Lf;->t([III)V

    .line 433
    .line 434
    .line 435
    :cond_11
    iget-object v2, v0, Lh6;->b:[I

    .line 436
    .line 437
    invoke-static {v2, v1}, Lf;->i([II)Z

    .line 438
    .line 439
    .line 440
    move-result v1

    .line 441
    if-eqz v1, :cond_12

    .line 442
    .line 443
    const/4 v8, 0x0

    .line 444
    :cond_12
    iget-object v1, v0, Lh6;->b:[I

    .line 445
    .line 446
    invoke-virtual {v0, v1, v4}, Lh6;->x([II)I

    .line 447
    .line 448
    .line 449
    move-result v4

    .line 450
    goto :goto_a

    .line 451
    :cond_13
    iget v1, v0, Lh6;->o:I

    .line 452
    .line 453
    add-int/2addr v1, v8

    .line 454
    iput v1, v0, Lh6;->o:I

    .line 455
    .line 456
    return-void

    .line 457
    :cond_14
    const-string v0, "Expected to be at the end of a group"

    .line 458
    .line 459
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    .line 460
    .line 461
    .line 462
    throw v16
.end method

.method public final j()V
    .registers 4

    .line 1
    iget v0, p0, Lh6;->n:I

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    if-lez v0, :cond_2

    .line 5
    .line 6
    add-int/lit8 v0, v0, -0x1

    .line 7
    .line 8
    iput v0, p0, Lh6;->n:I

    .line 9
    .line 10
    if-nez v0, :cond_1

    .line 11
    .line 12
    iget-object v0, p0, Lh6;->r:Ll2;

    .line 13
    .line 14
    iget v0, v0, Ll2;->b:I

    .line 15
    .line 16
    iget-object v2, p0, Lh6;->p:Ll2;

    .line 17
    .line 18
    iget v2, v2, Ll2;->b:I

    .line 19
    .line 20
    if-ne v0, v2, :cond_0

    .line 21
    .line 22
    invoke-virtual {p0}, Lh6;->m()I

    .line 23
    .line 24
    .line 25
    move-result v0

    .line 26
    iget v1, p0, Lh6;->h:I

    .line 27
    .line 28
    sub-int/2addr v0, v1

    .line 29
    iget-object v1, p0, Lh6;->q:Ll2;

    .line 30
    .line 31
    invoke-virtual {v1}, Ll2;->b()I

    .line 32
    .line 33
    .line 34
    move-result v1

    .line 35
    sub-int/2addr v0, v1

    .line 36
    iput v0, p0, Lh6;->u:I

    .line 37
    .line 38
    return-void

    .line 39
    :cond_0
    const-string p0, "startGroup/endGroup mismatch while inserting"

    .line 40
    .line 41
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 42
    .line 43
    .line 44
    throw v1

    .line 45
    :cond_1
    return-void

    .line 46
    :cond_2
    const-string p0, "Unbalanced begin/end insert"

    .line 47
    .line 48
    invoke-static {p0}, Lf;->p(Ljava/lang/String;)V

    .line 49
    .line 50
    .line 51
    throw v1
.end method

.method public final k(I)V
    .registers 7

    .line 1
    iget v0, p0, Lh6;->n:I

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    const/4 v2, 0x1

    .line 5
    if-gtz v0, :cond_0

    .line 6
    .line 7
    move v0, v2

    .line 8
    goto :goto_0

    .line 9
    :cond_0
    move v0, v1

    .line 10
    :goto_0
    const/4 v3, 0x0

    .line 11
    if-eqz v0, :cond_4

    .line 12
    .line 13
    iget v0, p0, Lh6;->v:I

    .line 14
    .line 15
    if-eq v0, p1, :cond_3

    .line 16
    .line 17
    if-lt p1, v0, :cond_1

    .line 18
    .line 19
    iget v4, p0, Lh6;->u:I

    .line 20
    .line 21
    if-ge p1, v4, :cond_1

    .line 22
    .line 23
    move v1, v2

    .line 24
    :cond_1
    if-eqz v1, :cond_2

    .line 25
    .line 26
    iget v0, p0, Lh6;->t:I

    .line 27
    .line 28
    iget v1, p0, Lh6;->i:I

    .line 29
    .line 30
    iget v2, p0, Lh6;->j:I

    .line 31
    .line 32
    iput p1, p0, Lh6;->t:I

    .line 33
    .line 34
    invoke-virtual {p0}, Lh6;->E()V

    .line 35
    .line 36
    .line 37
    iput v0, p0, Lh6;->t:I

    .line 38
    .line 39
    iput v1, p0, Lh6;->i:I

    .line 40
    .line 41
    iput v2, p0, Lh6;->j:I

    .line 42
    .line 43
    return-void

    .line 44
    :cond_2
    new-instance p0, Ljava/lang/StringBuilder;

    .line 45
    .line 46
    const-string v1, "Started group at "

    .line 47
    .line 48
    invoke-direct {p0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 49
    .line 50
    .line 51
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 52
    .line 53
    .line 54
    const-string p1, " must be a subgroup of the group at "

    .line 55
    .line 56
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 57
    .line 58
    .line 59
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 60
    .line 61
    .line 62
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 63
    .line 64
    .line 65
    move-result-object p0

    .line 66
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 67
    .line 68
    .line 69
    throw v3

    .line 70
    :cond_3
    return-void

    .line 71
    :cond_4
    const-string p0, "Cannot call ensureStarted() while inserting"

    .line 72
    .line 73
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 74
    .line 75
    .line 76
    throw v3
.end method

.method public final l(III)V
    .registers 6

    .line 1
    iget v0, p0, Lh6;->g:I

    .line 2
    .line 3
    if-lt p1, v0, :cond_0

    .line 4
    .line 5
    invoke-virtual {p0}, Lh6;->o()I

    .line 6
    .line 7
    .line 8
    move-result v0

    .line 9
    sub-int/2addr v0, p1

    .line 10
    add-int/lit8 v0, v0, 0x2

    .line 11
    .line 12
    neg-int p1, v0

    .line 13
    :cond_0
    :goto_0
    if-ge p3, p2, :cond_1

    .line 14
    .line 15
    iget-object v0, p0, Lh6;->b:[I

    .line 16
    .line 17
    invoke-virtual {p0, p3}, Lh6;->p(I)I

    .line 18
    .line 19
    .line 20
    move-result v1

    .line 21
    mul-int/lit8 v1, v1, 0x5

    .line 22
    .line 23
    add-int/lit8 v1, v1, 0x2

    .line 24
    .line 25
    aput p1, v0, v1

    .line 26
    .line 27
    iget-object v0, p0, Lh6;->b:[I

    .line 28
    .line 29
    invoke-virtual {p0, p3}, Lh6;->p(I)I

    .line 30
    .line 31
    .line 32
    move-result v1

    .line 33
    mul-int/lit8 v1, v1, 0x5

    .line 34
    .line 35
    add-int/lit8 v1, v1, 0x3

    .line 36
    .line 37
    aget v0, v0, v1

    .line 38
    .line 39
    add-int/2addr v0, p3

    .line 40
    add-int/lit8 v1, p3, 0x1

    .line 41
    .line 42
    invoke-virtual {p0, p3, v0, v1}, Lh6;->l(III)V

    .line 43
    .line 44
    .line 45
    move p3, v0

    .line 46
    goto :goto_0

    .line 47
    :cond_1
    return-void
.end method

.method public final m()I
    .registers 1

    .line 1
    iget-object p0, p0, Lh6;->b:[I

    .line 2
    .line 3
    array-length p0, p0

    .line 4
    div-int/lit8 p0, p0, 0x5

    .line 5
    .line 6
    return p0
.end method

.method public final n()I
    .registers 4

    .line 1
    iget v0, p0, Lh6;->i:I

    .line 2
    .line 3
    iget v1, p0, Lh6;->v:I

    .line 4
    .line 5
    iget-object v2, p0, Lh6;->b:[I

    .line 6
    .line 7
    invoke-virtual {p0, v1}, Lh6;->p(I)I

    .line 8
    .line 9
    .line 10
    move-result v1

    .line 11
    invoke-virtual {p0, v2, v1}, Lh6;->D([II)I

    .line 12
    .line 13
    .line 14
    move-result v1

    .line 15
    sub-int/2addr v0, v1

    .line 16
    iget-object v1, p0, Lh6;->s:Lo3;

    .line 17
    .line 18
    if-eqz v1, :cond_0

    .line 19
    .line 20
    iget p0, p0, Lh6;->v:I

    .line 21
    .line 22
    invoke-virtual {v1, p0}, Lo3;->b(I)Ljava/lang/Object;

    .line 23
    .line 24
    .line 25
    move-result-object p0

    .line 26
    check-cast p0, Lr3;

    .line 27
    .line 28
    if-eqz p0, :cond_0

    .line 29
    .line 30
    iget p0, p0, Lr3;->b:I

    .line 31
    .line 32
    goto :goto_0

    .line 33
    :cond_0
    const/4 p0, 0x0

    .line 34
    :goto_0
    add-int/2addr v0, p0

    .line 35
    return v0
.end method

.method public final o()I
    .registers 2

    .line 1
    invoke-virtual {p0}, Lh6;->m()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    iget p0, p0, Lh6;->h:I

    .line 6
    .line 7
    sub-int/2addr v0, p0

    .line 8
    return v0
.end method

.method public final p(I)I
    .registers 3

    .line 1
    iget v0, p0, Lh6;->g:I

    .line 2
    .line 3
    if-ge p1, v0, :cond_0

    .line 4
    .line 5
    return p1

    .line 6
    :cond_0
    iget p0, p0, Lh6;->h:I

    .line 7
    .line 8
    add-int/2addr p1, p0

    .line 9
    return p1
.end method

.method public final q(I)I
    .registers 3

    .line 1
    iget-object v0, p0, Lh6;->b:[I

    .line 2
    .line 3
    invoke-virtual {p0, p1}, Lh6;->p(I)I

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    mul-int/lit8 p0, p0, 0x5

    .line 8
    .line 9
    add-int/lit8 p0, p0, 0x3

    .line 10
    .line 11
    aget p0, v0, p0

    .line 12
    .line 13
    return p0
.end method

.method public final r(ILjava/lang/String;)Ld2;
    .registers 9

    .line 1
    iget-object v0, p0, Lh6;->e:Ljava/util/HashMap;

    .line 2
    .line 3
    if-eqz v0, :cond_3

    .line 4
    .line 5
    invoke-virtual {p0, p1}, Lh6;->b(I)Le;

    .line 6
    .line 7
    .line 8
    move-result-object v1

    .line 9
    invoke-virtual {v0, v1}, Ljava/util/HashMap;->get(Ljava/lang/Object;)Ljava/lang/Object;

    .line 10
    .line 11
    .line 12
    move-result-object v2

    .line 13
    if-nez v2, :cond_2

    .line 14
    .line 15
    new-instance v2, Ld2;

    .line 16
    .line 17
    const/4 v3, 0x0

    .line 18
    invoke-direct {v2, v3}, Ld2;-><init>(I)V

    .line 19
    .line 20
    .line 21
    if-nez p2, :cond_1

    .line 22
    .line 23
    add-int/lit8 p1, p1, 0x1

    .line 24
    .line 25
    iget p2, p0, Lh6;->t:I

    .line 26
    .line 27
    :goto_0
    if-ge p1, p2, :cond_1

    .line 28
    .line 29
    invoke-virtual {v2}, Ld2;->b()Ld2;

    .line 30
    .line 31
    .line 32
    move-result-object v3

    .line 33
    invoke-virtual {p0, p1}, Lh6;->b(I)Le;

    .line 34
    .line 35
    .line 36
    move-result-object v4

    .line 37
    iget-object v5, v3, Ld2;->a:Ljava/util/ArrayList;

    .line 38
    .line 39
    if-nez v5, :cond_0

    .line 40
    .line 41
    new-instance v5, Ljava/util/ArrayList;

    .line 42
    .line 43
    invoke-direct {v5}, Ljava/util/ArrayList;-><init>()V

    .line 44
    .line 45
    .line 46
    :cond_0
    iput-object v5, v3, Ld2;->a:Ljava/util/ArrayList;

    .line 47
    .line 48
    invoke-virtual {v5, v4}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 49
    .line 50
    .line 51
    iget-object v3, p0, Lh6;->b:[I

    .line 52
    .line 53
    mul-int/lit8 v4, p1, 0x5

    .line 54
    .line 55
    add-int/lit8 v4, v4, 0x3

    .line 56
    .line 57
    aget v3, v3, v4

    .line 58
    .line 59
    add-int/2addr p1, v3

    .line 60
    goto :goto_0

    .line 61
    :cond_1
    invoke-virtual {v0, v1, v2}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 62
    .line 63
    .line 64
    :cond_2
    check-cast v2, Ld2;

    .line 65
    .line 66
    return-object v2

    .line 67
    :cond_3
    const/4 p0, 0x0

    .line 68
    return-object p0
.end method

.method public final s(I)V
    .registers 13

    .line 1
    if-lez p1, :cond_5

    .line 2
    .line 3
    iget v0, p0, Lh6;->t:I

    .line 4
    .line 5
    invoke-virtual {p0, v0}, Lh6;->v(I)V

    .line 6
    .line 7
    .line 8
    iget v1, p0, Lh6;->g:I

    .line 9
    .line 10
    iget v2, p0, Lh6;->h:I

    .line 11
    .line 12
    iget-object v3, p0, Lh6;->b:[I

    .line 13
    .line 14
    array-length v4, v3

    .line 15
    div-int/lit8 v4, v4, 0x5

    .line 16
    .line 17
    sub-int v5, v4, v2

    .line 18
    .line 19
    const/4 v6, 0x0

    .line 20
    if-ge v2, p1, :cond_0

    .line 21
    .line 22
    shl-int/lit8 v7, v4, 0x1

    .line 23
    .line 24
    add-int v8, v5, p1

    .line 25
    .line 26
    invoke-static {v7, v8}, Ljava/lang/Math;->max(II)I

    .line 27
    .line 28
    .line 29
    move-result v7

    .line 30
    const/16 v8, 0x20

    .line 31
    .line 32
    invoke-static {v7, v8}, Ljava/lang/Math;->max(II)I

    .line 33
    .line 34
    .line 35
    move-result v7

    .line 36
    mul-int/lit8 v8, v7, 0x5

    .line 37
    .line 38
    new-array v8, v8, [I

    .line 39
    .line 40
    sub-int/2addr v7, v5

    .line 41
    add-int/2addr v2, v1

    .line 42
    add-int v9, v1, v7

    .line 43
    .line 44
    mul-int/lit8 v10, v1, 0x5

    .line 45
    .line 46
    invoke-static {v3, v8, v6, v6, v10}, Li;->n([I[IIII)V

    .line 47
    .line 48
    .line 49
    mul-int/lit8 v9, v9, 0x5

    .line 50
    .line 51
    mul-int/lit8 v2, v2, 0x5

    .line 52
    .line 53
    mul-int/lit8 v4, v4, 0x5

    .line 54
    .line 55
    invoke-static {v3, v8, v9, v2, v4}, Li;->n([I[IIII)V

    .line 56
    .line 57
    .line 58
    iput-object v8, p0, Lh6;->b:[I

    .line 59
    .line 60
    move v2, v7

    .line 61
    move-object v3, v8

    .line 62
    :cond_0
    iget v4, p0, Lh6;->u:I

    .line 63
    .line 64
    if-lt v4, v1, :cond_1

    .line 65
    .line 66
    add-int/2addr v4, p1

    .line 67
    iput v4, p0, Lh6;->u:I

    .line 68
    .line 69
    :cond_1
    add-int v4, v1, p1

    .line 70
    .line 71
    iput v4, p0, Lh6;->g:I

    .line 72
    .line 73
    sub-int/2addr v2, p1

    .line 74
    iput v2, p0, Lh6;->h:I

    .line 75
    .line 76
    if-lez v5, :cond_2

    .line 77
    .line 78
    add-int/2addr v0, p1

    .line 79
    invoke-virtual {p0, v0}, Lh6;->p(I)I

    .line 80
    .line 81
    .line 82
    move-result v0

    .line 83
    invoke-virtual {p0, v3, v0}, Lh6;->f([II)I

    .line 84
    .line 85
    .line 86
    move-result v0

    .line 87
    goto :goto_0

    .line 88
    :cond_2
    move v0, v6

    .line 89
    :goto_0
    iget v2, p0, Lh6;->m:I

    .line 90
    .line 91
    if-lt v2, v1, :cond_3

    .line 92
    .line 93
    iget v6, p0, Lh6;->k:I

    .line 94
    .line 95
    :cond_3
    iget v2, p0, Lh6;->l:I

    .line 96
    .line 97
    iget-object v3, p0, Lh6;->c:[Ljava/lang/Object;

    .line 98
    .line 99
    array-length v3, v3

    .line 100
    invoke-static {v0, v6, v2, v3}, Lh6;->h(IIII)I

    .line 101
    .line 102
    .line 103
    move-result v0

    .line 104
    move v2, v1

    .line 105
    :goto_1
    if-ge v2, v4, :cond_4

    .line 106
    .line 107
    iget-object v3, p0, Lh6;->b:[I

    .line 108
    .line 109
    mul-int/lit8 v5, v2, 0x5

    .line 110
    .line 111
    add-int/lit8 v5, v5, 0x4

    .line 112
    .line 113
    aput v0, v3, v5

    .line 114
    .line 115
    add-int/lit8 v2, v2, 0x1

    .line 116
    .line 117
    goto :goto_1

    .line 118
    :cond_4
    iget v0, p0, Lh6;->m:I

    .line 119
    .line 120
    if-lt v0, v1, :cond_5

    .line 121
    .line 122
    add-int/2addr v0, p1

    .line 123
    iput v0, p0, Lh6;->m:I

    .line 124
    .line 125
    :cond_5
    return-void
.end method

.method public final t(II)V
    .registers 12

    .line 1
    if-lez p1, :cond_3

    .line 2
    .line 3
    iget v0, p0, Lh6;->i:I

    .line 4
    .line 5
    invoke-virtual {p0, v0, p2}, Lh6;->w(II)V

    .line 6
    .line 7
    .line 8
    iget p2, p0, Lh6;->k:I

    .line 9
    .line 10
    iget v0, p0, Lh6;->l:I

    .line 11
    .line 12
    if-ge v0, p1, :cond_1

    .line 13
    .line 14
    iget-object v1, p0, Lh6;->c:[Ljava/lang/Object;

    .line 15
    .line 16
    array-length v2, v1

    .line 17
    sub-int v3, v2, v0

    .line 18
    .line 19
    shl-int/lit8 v4, v2, 0x1

    .line 20
    .line 21
    add-int v5, v3, p1

    .line 22
    .line 23
    invoke-static {v4, v5}, Ljava/lang/Math;->max(II)I

    .line 24
    .line 25
    .line 26
    move-result v4

    .line 27
    const/16 v5, 0x20

    .line 28
    .line 29
    invoke-static {v4, v5}, Ljava/lang/Math;->max(II)I

    .line 30
    .line 31
    .line 32
    move-result v4

    .line 33
    new-array v5, v4, [Ljava/lang/Object;

    .line 34
    .line 35
    const/4 v6, 0x0

    .line 36
    move v7, v6

    .line 37
    :goto_0
    if-ge v7, v4, :cond_0

    .line 38
    .line 39
    const/4 v8, 0x0

    .line 40
    aput-object v8, v5, v7

    .line 41
    .line 42
    add-int/lit8 v7, v7, 0x1

    .line 43
    .line 44
    goto :goto_0

    .line 45
    :cond_0
    sub-int/2addr v4, v3

    .line 46
    add-int/2addr v0, p2

    .line 47
    add-int v3, p2, v4

    .line 48
    .line 49
    invoke-static {v1, v5, v6, v6, p2}, Li;->o([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 50
    .line 51
    .line 52
    invoke-static {v1, v5, v3, v0, v2}, Li;->o([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 53
    .line 54
    .line 55
    iput-object v5, p0, Lh6;->c:[Ljava/lang/Object;

    .line 56
    .line 57
    move v0, v4

    .line 58
    :cond_1
    iget v1, p0, Lh6;->j:I

    .line 59
    .line 60
    if-lt v1, p2, :cond_2

    .line 61
    .line 62
    add-int/2addr v1, p1

    .line 63
    iput v1, p0, Lh6;->j:I

    .line 64
    .line 65
    :cond_2
    add-int/2addr p2, p1

    .line 66
    iput p2, p0, Lh6;->k:I

    .line 67
    .line 68
    sub-int/2addr v0, p1

    .line 69
    iput v0, p0, Lh6;->l:I

    .line 70
    .line 71
    :cond_3
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    const-string v1, "SlotWriter(current = "

    .line 4
    .line 5
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    iget v1, p0, Lh6;->t:I

    .line 9
    .line 10
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 11
    .line 12
    .line 13
    const-string v1, " end="

    .line 14
    .line 15
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 16
    .line 17
    .line 18
    iget v1, p0, Lh6;->u:I

    .line 19
    .line 20
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 21
    .line 22
    .line 23
    const-string v1, " size = "

    .line 24
    .line 25
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 26
    .line 27
    .line 28
    invoke-virtual {p0}, Lh6;->o()I

    .line 29
    .line 30
    .line 31
    move-result v1

    .line 32
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 33
    .line 34
    .line 35
    const-string v1, " gap="

    .line 36
    .line 37
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 38
    .line 39
    .line 40
    iget v1, p0, Lh6;->g:I

    .line 41
    .line 42
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 43
    .line 44
    .line 45
    const/16 v1, 0x2d

    .line 46
    .line 47
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 48
    .line 49
    .line 50
    iget v1, p0, Lh6;->g:I

    .line 51
    .line 52
    iget p0, p0, Lh6;->h:I

    .line 53
    .line 54
    add-int/2addr v1, p0

    .line 55
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 56
    .line 57
    .line 58
    const/16 p0, 0x29

    .line 59
    .line 60
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 61
    .line 62
    .line 63
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 64
    .line 65
    .line 66
    move-result-object p0

    .line 67
    return-object p0
.end method

.method public final u(Lf6;I)V
    .registers 18

    .line 1
    move-object/from16 v0, p1

    .line 2
    .line 3
    iget v1, p0, Lh6;->n:I

    .line 4
    .line 5
    const/4 v7, 0x0

    .line 6
    const/4 v8, 0x1

    .line 7
    if-lez v1, :cond_0

    .line 8
    .line 9
    move v1, v8

    .line 10
    goto :goto_0

    .line 11
    :cond_0
    move v1, v7

    .line 12
    :goto_0
    invoke-static {v1}, Lm2;->k(Z)V

    .line 13
    .line 14
    .line 15
    if-nez p2, :cond_1

    .line 16
    .line 17
    iget v1, p0, Lh6;->t:I

    .line 18
    .line 19
    if-nez v1, :cond_1

    .line 20
    .line 21
    iget-object v1, p0, Lh6;->a:Lf6;

    .line 22
    .line 23
    iget v1, v1, Lf6;->b:I

    .line 24
    .line 25
    if-nez v1, :cond_1

    .line 26
    .line 27
    iget-object v1, v0, Lf6;->a:[I

    .line 28
    .line 29
    mul-int/lit8 v2, p2, 0x5

    .line 30
    .line 31
    add-int/lit8 v2, v2, 0x3

    .line 32
    .line 33
    aget v2, v1, v2

    .line 34
    .line 35
    iget v4, v0, Lf6;->b:I

    .line 36
    .line 37
    if-ne v2, v4, :cond_1

    .line 38
    .line 39
    iget-object v2, p0, Lh6;->b:[I

    .line 40
    .line 41
    iget-object v5, p0, Lh6;->c:[Ljava/lang/Object;

    .line 42
    .line 43
    iget-object v6, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 44
    .line 45
    iget-object v8, p0, Lh6;->e:Ljava/util/HashMap;

    .line 46
    .line 47
    iget-object v9, p0, Lh6;->f:Lo3;

    .line 48
    .line 49
    iget-object v10, v0, Lf6;->c:[Ljava/lang/Object;

    .line 50
    .line 51
    iget v11, v0, Lf6;->d:I

    .line 52
    .line 53
    iget-object v12, v0, Lf6;->i:Ljava/util/HashMap;

    .line 54
    .line 55
    iget-object v13, v0, Lf6;->j:Lo3;

    .line 56
    .line 57
    iput-object v1, p0, Lh6;->b:[I

    .line 58
    .line 59
    iput-object v10, p0, Lh6;->c:[Ljava/lang/Object;

    .line 60
    .line 61
    iget-object v14, v0, Lf6;->h:Ljava/util/ArrayList;

    .line 62
    .line 63
    iput-object v14, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 64
    .line 65
    iput v4, p0, Lh6;->g:I

    .line 66
    .line 67
    array-length v1, v1

    .line 68
    div-int/lit8 v1, v1, 0x5

    .line 69
    .line 70
    sub-int/2addr v1, v4

    .line 71
    iput v1, p0, Lh6;->h:I

    .line 72
    .line 73
    iput v11, p0, Lh6;->k:I

    .line 74
    .line 75
    array-length v1, v10

    .line 76
    sub-int/2addr v1, v11

    .line 77
    iput v1, p0, Lh6;->l:I

    .line 78
    .line 79
    iput v4, p0, Lh6;->m:I

    .line 80
    .line 81
    iput-object v12, p0, Lh6;->e:Ljava/util/HashMap;

    .line 82
    .line 83
    iput-object v13, p0, Lh6;->f:Lo3;

    .line 84
    .line 85
    iput-object v2, v0, Lf6;->a:[I

    .line 86
    .line 87
    iput v7, v0, Lf6;->b:I

    .line 88
    .line 89
    iput-object v5, v0, Lf6;->c:[Ljava/lang/Object;

    .line 90
    .line 91
    iput v7, v0, Lf6;->d:I

    .line 92
    .line 93
    iput-object v6, v0, Lf6;->h:Ljava/util/ArrayList;

    .line 94
    .line 95
    iput-object v8, v0, Lf6;->i:Ljava/util/HashMap;

    .line 96
    .line 97
    iput-object v9, v0, Lf6;->j:Lo3;

    .line 98
    .line 99
    return-void

    .line 100
    :cond_1
    invoke-virtual {v0}, Lf6;->c()Lh6;

    .line 101
    .line 102
    .line 103
    move-result-object v1

    .line 104
    const/4 v4, 0x1

    .line 105
    const/4 v5, 0x1

    .line 106
    const/4 v6, 0x0

    .line 107
    move-object v3, p0

    .line 108
    move/from16 v2, p2

    .line 109
    .line 110
    :try_start_0
    invoke-static/range {v1 .. v6}, Lm2;->g(Lh6;ILh6;ZZZ)Ljava/util/List;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 111
    .line 112
    .line 113
    invoke-virtual {v1, v8}, Lh6;->e(Z)V

    .line 114
    .line 115
    .line 116
    return-void

    .line 117
    :catchall_0
    move-exception v0

    .line 118
    invoke-virtual {v1, v7}, Lh6;->e(Z)V

    .line 119
    .line 120
    .line 121
    throw v0
.end method

.method public final v(I)V
    .registers 10

    .line 1
    iget v0, p0, Lh6;->h:I

    .line 2
    .line 3
    iget v1, p0, Lh6;->g:I

    .line 4
    .line 5
    if-eq v1, p1, :cond_a

    .line 6
    .line 7
    iget-object v2, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 8
    .line 9
    invoke-virtual {v2}, Ljava/util/ArrayList;->isEmpty()Z

    .line 10
    .line 11
    .line 12
    move-result v2

    .line 13
    if-nez v2, :cond_1

    .line 14
    .line 15
    iget v2, p0, Lh6;->h:I

    .line 16
    .line 17
    invoke-virtual {p0}, Lh6;->m()I

    .line 18
    .line 19
    .line 20
    move-result v3

    .line 21
    sub-int/2addr v3, v2

    .line 22
    iget-object v2, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 23
    .line 24
    if-ge v1, p1, :cond_0

    .line 25
    .line 26
    invoke-static {v2, v1, v3}, Lf;->j(Ljava/util/ArrayList;II)I

    .line 27
    .line 28
    .line 29
    move-result v2

    .line 30
    :goto_0
    iget-object v4, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 31
    .line 32
    invoke-virtual {v4}, Ljava/util/ArrayList;->size()I

    .line 33
    .line 34
    .line 35
    move-result v4

    .line 36
    if-ge v2, v4, :cond_1

    .line 37
    .line 38
    iget-object v4, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 39
    .line 40
    invoke-virtual {v4, v2}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 41
    .line 42
    .line 43
    move-result-object v4

    .line 44
    check-cast v4, Le;

    .line 45
    .line 46
    iget v5, v4, Le;->a:I

    .line 47
    .line 48
    if-gez v5, :cond_1

    .line 49
    .line 50
    add-int/2addr v5, v3

    .line 51
    if-ge v5, p1, :cond_1

    .line 52
    .line 53
    iput v5, v4, Le;->a:I

    .line 54
    .line 55
    add-int/lit8 v2, v2, 0x1

    .line 56
    .line 57
    goto :goto_0

    .line 58
    :cond_0
    invoke-static {v2, p1, v3}, Lf;->j(Ljava/util/ArrayList;II)I

    .line 59
    .line 60
    .line 61
    move-result v2

    .line 62
    :goto_1
    iget-object v4, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 63
    .line 64
    invoke-virtual {v4}, Ljava/util/ArrayList;->size()I

    .line 65
    .line 66
    .line 67
    move-result v4

    .line 68
    if-ge v2, v4, :cond_1

    .line 69
    .line 70
    iget-object v4, p0, Lh6;->d:Ljava/util/ArrayList;

    .line 71
    .line 72
    invoke-virtual {v4, v2}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 73
    .line 74
    .line 75
    move-result-object v4

    .line 76
    check-cast v4, Le;

    .line 77
    .line 78
    iget v5, v4, Le;->a:I

    .line 79
    .line 80
    if-ltz v5, :cond_1

    .line 81
    .line 82
    sub-int v5, v3, v5

    .line 83
    .line 84
    neg-int v5, v5

    .line 85
    iput v5, v4, Le;->a:I

    .line 86
    .line 87
    add-int/lit8 v2, v2, 0x1

    .line 88
    .line 89
    goto :goto_1

    .line 90
    :cond_1
    if-lez v0, :cond_3

    .line 91
    .line 92
    iget-object v2, p0, Lh6;->b:[I

    .line 93
    .line 94
    mul-int/lit8 v3, p1, 0x5

    .line 95
    .line 96
    mul-int/lit8 v4, v0, 0x5

    .line 97
    .line 98
    mul-int/lit8 v5, v1, 0x5

    .line 99
    .line 100
    if-ge p1, v1, :cond_2

    .line 101
    .line 102
    add-int/2addr v4, v3

    .line 103
    invoke-static {v2, v2, v4, v3, v5}, Li;->n([I[IIII)V

    .line 104
    .line 105
    .line 106
    goto :goto_2

    .line 107
    :cond_2
    add-int v6, v5, v4

    .line 108
    .line 109
    add-int/2addr v3, v4

    .line 110
    invoke-static {v2, v2, v5, v6, v3}, Li;->n([I[IIII)V

    .line 111
    .line 112
    .line 113
    :cond_3
    :goto_2
    if-ge p1, v1, :cond_4

    .line 114
    .line 115
    add-int v1, p1, v0

    .line 116
    .line 117
    :cond_4
    invoke-virtual {p0}, Lh6;->m()I

    .line 118
    .line 119
    .line 120
    move-result v2

    .line 121
    if-ge v1, v2, :cond_5

    .line 122
    .line 123
    const/4 v3, 0x1

    .line 124
    goto :goto_3

    .line 125
    :cond_5
    const/4 v3, 0x0

    .line 126
    :goto_3
    invoke-static {v3}, Lm2;->k(Z)V

    .line 127
    .line 128
    .line 129
    :cond_6
    :goto_4
    if-ge v1, v2, :cond_a

    .line 130
    .line 131
    iget-object v3, p0, Lh6;->b:[I

    .line 132
    .line 133
    mul-int/lit8 v4, v1, 0x5

    .line 134
    .line 135
    add-int/lit8 v4, v4, 0x2

    .line 136
    .line 137
    aget v3, v3, v4

    .line 138
    .line 139
    const/4 v5, -0x2

    .line 140
    if-le v3, v5, :cond_7

    .line 141
    .line 142
    move v6, v3

    .line 143
    goto :goto_5

    .line 144
    :cond_7
    invoke-virtual {p0}, Lh6;->o()I

    .line 145
    .line 146
    .line 147
    move-result v6

    .line 148
    add-int/2addr v6, v3

    .line 149
    sub-int/2addr v6, v5

    .line 150
    :goto_5
    if-lt v6, p1, :cond_8

    .line 151
    .line 152
    invoke-virtual {p0}, Lh6;->o()I

    .line 153
    .line 154
    .line 155
    move-result v7

    .line 156
    sub-int/2addr v7, v6

    .line 157
    sub-int/2addr v7, v5

    .line 158
    neg-int v6, v7

    .line 159
    :cond_8
    if-eq v6, v3, :cond_9

    .line 160
    .line 161
    iget-object v3, p0, Lh6;->b:[I

    .line 162
    .line 163
    aput v6, v3, v4

    .line 164
    .line 165
    :cond_9
    add-int/lit8 v1, v1, 0x1

    .line 166
    .line 167
    if-ne v1, p1, :cond_6

    .line 168
    .line 169
    add-int/2addr v1, v0

    .line 170
    goto :goto_4

    .line 171
    :cond_a
    iput p1, p0, Lh6;->g:I

    .line 172
    .line 173
    return-void
.end method

.method public final w(II)V
    .registers 11

    .line 1
    iget v0, p0, Lh6;->l:I

    .line 2
    .line 3
    iget v1, p0, Lh6;->k:I

    .line 4
    .line 5
    iget v2, p0, Lh6;->m:I

    .line 6
    .line 7
    if-eq v1, p1, :cond_1

    .line 8
    .line 9
    iget-object v3, p0, Lh6;->c:[Ljava/lang/Object;

    .line 10
    .line 11
    if-ge p1, v1, :cond_0

    .line 12
    .line 13
    add-int v4, p1, v0

    .line 14
    .line 15
    invoke-static {v3, v3, v4, p1, v1}, Li;->o([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 16
    .line 17
    .line 18
    goto :goto_0

    .line 19
    :cond_0
    add-int v4, v1, v0

    .line 20
    .line 21
    add-int v5, p1, v0

    .line 22
    .line 23
    invoke-static {v3, v3, v1, v4, v5}, Li;->o([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 24
    .line 25
    .line 26
    :cond_1
    :goto_0
    add-int/lit8 p2, p2, 0x1

    .line 27
    .line 28
    invoke-virtual {p0}, Lh6;->o()I

    .line 29
    .line 30
    .line 31
    move-result v1

    .line 32
    invoke-static {p2, v1}, Ljava/lang/Math;->min(II)I

    .line 33
    .line 34
    .line 35
    move-result p2

    .line 36
    if-eq v2, p2, :cond_8

    .line 37
    .line 38
    iget-object v1, p0, Lh6;->c:[Ljava/lang/Object;

    .line 39
    .line 40
    array-length v1, v1

    .line 41
    sub-int/2addr v1, v0

    .line 42
    const/4 v0, 0x0

    .line 43
    if-ge p2, v2, :cond_4

    .line 44
    .line 45
    invoke-virtual {p0, p2}, Lh6;->p(I)I

    .line 46
    .line 47
    .line 48
    move-result v3

    .line 49
    invoke-virtual {p0, v2}, Lh6;->p(I)I

    .line 50
    .line 51
    .line 52
    move-result v2

    .line 53
    iget v4, p0, Lh6;->g:I

    .line 54
    .line 55
    :cond_2
    :goto_1
    if-ge v3, v2, :cond_7

    .line 56
    .line 57
    iget-object v5, p0, Lh6;->b:[I

    .line 58
    .line 59
    mul-int/lit8 v6, v3, 0x5

    .line 60
    .line 61
    add-int/lit8 v6, v6, 0x4

    .line 62
    .line 63
    aget v7, v5, v6

    .line 64
    .line 65
    if-ltz v7, :cond_3

    .line 66
    .line 67
    sub-int v7, v1, v7

    .line 68
    .line 69
    add-int/lit8 v7, v7, 0x1

    .line 70
    .line 71
    neg-int v7, v7

    .line 72
    aput v7, v5, v6

    .line 73
    .line 74
    add-int/lit8 v3, v3, 0x1

    .line 75
    .line 76
    if-ne v3, v4, :cond_2

    .line 77
    .line 78
    iget v5, p0, Lh6;->h:I

    .line 79
    .line 80
    add-int/2addr v3, v5

    .line 81
    goto :goto_1

    .line 82
    :cond_3
    const-string p0, "Unexpected anchor value, expected a positive anchor"

    .line 83
    .line 84
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 85
    .line 86
    .line 87
    throw v0

    .line 88
    :cond_4
    invoke-virtual {p0, v2}, Lh6;->p(I)I

    .line 89
    .line 90
    .line 91
    move-result v2

    .line 92
    invoke-virtual {p0, p2}, Lh6;->p(I)I

    .line 93
    .line 94
    .line 95
    move-result v3

    .line 96
    :cond_5
    :goto_2
    if-ge v2, v3, :cond_7

    .line 97
    .line 98
    iget-object v4, p0, Lh6;->b:[I

    .line 99
    .line 100
    mul-int/lit8 v5, v2, 0x5

    .line 101
    .line 102
    add-int/lit8 v5, v5, 0x4

    .line 103
    .line 104
    aget v6, v4, v5

    .line 105
    .line 106
    if-gez v6, :cond_6

    .line 107
    .line 108
    add-int/2addr v6, v1

    .line 109
    add-int/lit8 v6, v6, 0x1

    .line 110
    .line 111
    aput v6, v4, v5

    .line 112
    .line 113
    add-int/lit8 v2, v2, 0x1

    .line 114
    .line 115
    iget v4, p0, Lh6;->g:I

    .line 116
    .line 117
    if-ne v2, v4, :cond_5

    .line 118
    .line 119
    iget v4, p0, Lh6;->h:I

    .line 120
    .line 121
    add-int/2addr v2, v4

    .line 122
    goto :goto_2

    .line 123
    :cond_6
    const-string p0, "Unexpected anchor value, expected a negative anchor"

    .line 124
    .line 125
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 126
    .line 127
    .line 128
    throw v0

    .line 129
    :cond_7
    iput p2, p0, Lh6;->m:I

    .line 130
    .line 131
    :cond_8
    iput p1, p0, Lh6;->k:I

    .line 132
    .line 133
    return-void
.end method

.method public final x([II)I
    .registers 3

    .line 1
    invoke-virtual {p0, p2}, Lh6;->p(I)I

    .line 2
    .line 3
    .line 4
    move-result p2

    .line 5
    invoke-static {p1, p2}, Lf;->l([II)I

    .line 6
    .line 7
    .line 8
    move-result p1

    .line 9
    const/4 p2, -0x2

    .line 10
    if-le p1, p2, :cond_0

    .line 11
    .line 12
    return p1

    .line 13
    :cond_0
    invoke-virtual {p0}, Lh6;->o()I

    .line 14
    .line 15
    .line 16
    move-result p0

    .line 17
    add-int/2addr p0, p1

    .line 18
    sub-int/2addr p0, p2

    .line 19
    return p0
.end method

.method public final y(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 1
    iget v0, p0, Lh6;->n:I

    .line 2
    .line 3
    const/4 v1, 0x1

    .line 4
    if-lez v0, :cond_0

    .line 5
    .line 6
    iget v0, p0, Lh6;->v:I

    .line 7
    .line 8
    invoke-virtual {p0, v1, v0}, Lh6;->t(II)V

    .line 9
    .line 10
    .line 11
    :cond_0
    iget-object v0, p0, Lh6;->c:[Ljava/lang/Object;

    .line 12
    .line 13
    iget v2, p0, Lh6;->i:I

    .line 14
    .line 15
    add-int/lit8 v3, v2, 0x1

    .line 16
    .line 17
    iput v3, p0, Lh6;->i:I

    .line 18
    .line 19
    invoke-virtual {p0, v2}, Lh6;->g(I)I

    .line 20
    .line 21
    .line 22
    move-result v2

    .line 23
    aget-object v0, v0, v2

    .line 24
    .line 25
    iget v2, p0, Lh6;->i:I

    .line 26
    .line 27
    iget v3, p0, Lh6;->j:I

    .line 28
    .line 29
    if-gt v2, v3, :cond_1

    .line 30
    .line 31
    iget-object v3, p0, Lh6;->c:[Ljava/lang/Object;

    .line 32
    .line 33
    sub-int/2addr v2, v1

    .line 34
    invoke-virtual {p0, v2}, Lh6;->g(I)I

    .line 35
    .line 36
    .line 37
    move-result p0

    .line 38
    aput-object p1, v3, p0

    .line 39
    .line 40
    return-object v0

    .line 41
    :cond_1
    const-string p0, "Writing to an invalid slot"

    .line 42
    .line 43
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 44
    .line 45
    .line 46
    const/4 p0, 0x0

    .line 47
    throw p0
.end method

.method public final z()Z
    .registers 9

    .line 1
    iget v0, p0, Lh6;->n:I

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    if-nez v0, :cond_5

    .line 5
    .line 6
    iget v0, p0, Lh6;->t:I

    .line 7
    .line 8
    iget v2, p0, Lh6;->i:I

    .line 9
    .line 10
    iget-object v3, p0, Lh6;->b:[I

    .line 11
    .line 12
    invoke-virtual {p0, v0}, Lh6;->p(I)I

    .line 13
    .line 14
    .line 15
    move-result v4

    .line 16
    invoke-virtual {p0, v3, v4}, Lh6;->f([II)I

    .line 17
    .line 18
    .line 19
    move-result v3

    .line 20
    iget v4, p0, Lh6;->t:I

    .line 21
    .line 22
    invoke-virtual {p0, v4}, Lh6;->p(I)I

    .line 23
    .line 24
    .line 25
    move-result v4

    .line 26
    iget v5, p0, Lh6;->t:I

    .line 27
    .line 28
    iget-object v6, p0, Lh6;->b:[I

    .line 29
    .line 30
    mul-int/lit8 v7, v4, 0x5

    .line 31
    .line 32
    add-int/lit8 v7, v7, 0x3

    .line 33
    .line 34
    aget v7, v6, v7

    .line 35
    .line 36
    add-int/2addr v7, v5

    .line 37
    iput v7, p0, Lh6;->t:I

    .line 38
    .line 39
    invoke-virtual {p0, v7}, Lh6;->p(I)I

    .line 40
    .line 41
    .line 42
    move-result v5

    .line 43
    invoke-virtual {p0, v6, v5}, Lh6;->f([II)I

    .line 44
    .line 45
    .line 46
    move-result v5

    .line 47
    iput v5, p0, Lh6;->i:I

    .line 48
    .line 49
    iget-object v5, p0, Lh6;->b:[I

    .line 50
    .line 51
    invoke-static {v5, v4}, Lf;->i([II)Z

    .line 52
    .line 53
    .line 54
    move-result v5

    .line 55
    if-eqz v5, :cond_0

    .line 56
    .line 57
    const/4 v4, 0x1

    .line 58
    goto :goto_0

    .line 59
    :cond_0
    iget-object v5, p0, Lh6;->b:[I

    .line 60
    .line 61
    invoke-static {v5, v4}, Lf;->k([II)I

    .line 62
    .line 63
    .line 64
    move-result v4

    .line 65
    :goto_0
    iget v5, p0, Lh6;->v:I

    .line 66
    .line 67
    iget-object v6, p0, Lh6;->e:Ljava/util/HashMap;

    .line 68
    .line 69
    if-eqz v6, :cond_1

    .line 70
    .line 71
    invoke-virtual {p0, v5}, Lh6;->G(I)Le;

    .line 72
    .line 73
    .line 74
    move-result-object v5

    .line 75
    if-eqz v5, :cond_1

    .line 76
    .line 77
    invoke-virtual {v6, v5}, Ljava/util/HashMap;->get(Ljava/lang/Object;)Ljava/lang/Object;

    .line 78
    .line 79
    .line 80
    move-result-object v1

    .line 81
    check-cast v1, Ld2;

    .line 82
    .line 83
    :cond_1
    if-eqz v1, :cond_2

    .line 84
    .line 85
    invoke-virtual {p0, v0}, Lh6;->G(I)Le;

    .line 86
    .line 87
    .line 88
    move-result-object v5

    .line 89
    if-eqz v5, :cond_2

    .line 90
    .line 91
    invoke-virtual {v1, v5}, Ld2;->c(Le;)Z

    .line 92
    .line 93
    .line 94
    :cond_2
    iget-object v1, p0, Lh6;->x:Lm5;

    .line 95
    .line 96
    if-eqz v1, :cond_4

    .line 97
    .line 98
    iget-object v5, v1, Lm5;->a:Ljava/util/ArrayList;

    .line 99
    .line 100
    :goto_1
    invoke-virtual {v5}, Ljava/util/ArrayList;->isEmpty()Z

    .line 101
    .line 102
    .line 103
    move-result v6

    .line 104
    if-nez v6, :cond_4

    .line 105
    .line 106
    invoke-virtual {v5}, Ljava/util/ArrayList;->isEmpty()Z

    .line 107
    .line 108
    .line 109
    move-result v6

    .line 110
    if-nez v6, :cond_3

    .line 111
    .line 112
    const/4 v6, 0x0

    .line 113
    invoke-virtual {v5, v6}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 114
    .line 115
    .line 116
    move-result-object v6

    .line 117
    check-cast v6, Ljava/lang/Number;

    .line 118
    .line 119
    invoke-virtual {v6}, Ljava/lang/Number;->intValue()I

    .line 120
    .line 121
    .line 122
    move-result v6

    .line 123
    if-lt v6, v0, :cond_4

    .line 124
    .line 125
    invoke-virtual {v1}, Lm5;->b()I

    .line 126
    .line 127
    .line 128
    goto :goto_1

    .line 129
    :cond_3
    new-instance p0, Ljava/util/NoSuchElementException;

    .line 130
    .line 131
    const-string v0, "List is empty."

    .line 132
    .line 133
    invoke-direct {p0, v0}, Ljava/util/NoSuchElementException;-><init>(Ljava/lang/String;)V

    .line 134
    .line 135
    .line 136
    throw p0

    .line 137
    :cond_4
    iget v1, p0, Lh6;->t:I

    .line 138
    .line 139
    sub-int/2addr v1, v0

    .line 140
    invoke-virtual {p0, v0, v1}, Lh6;->A(II)Z

    .line 141
    .line 142
    .line 143
    move-result v1

    .line 144
    iget v5, p0, Lh6;->i:I

    .line 145
    .line 146
    sub-int/2addr v5, v3

    .line 147
    add-int/lit8 v6, v0, -0x1

    .line 148
    .line 149
    invoke-virtual {p0, v3, v5, v6}, Lh6;->B(III)V

    .line 150
    .line 151
    .line 152
    iput v0, p0, Lh6;->t:I

    .line 153
    .line 154
    iput v2, p0, Lh6;->i:I

    .line 155
    .line 156
    iget v0, p0, Lh6;->o:I

    .line 157
    .line 158
    sub-int/2addr v0, v4

    .line 159
    iput v0, p0, Lh6;->o:I

    .line 160
    .line 161
    return v1

    .line 162
    :cond_5
    const-string p0, "Cannot remove group while inserting"

    .line 163
    .line 164
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 165
    .line 166
    .line 167
    throw v1
.end method
