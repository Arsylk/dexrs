.class public abstract Lm2;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# static fields
.field public static final a:Lf4;

.field public static final b:Lf4;

.field public static final c:Ly0;

.field public static final d:Lk3;

.field public static e:Lk3;


# direct methods
.method static synthetic constructor <clinit>()V
    .registers 2

    .line 1
    new-instance v0, Lf4;

    .line 2
    .line 3
    const-string v1, "provider"

    .line 4
    .line 5
    invoke-direct {v0, v1}, Lf4;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    sput-object v0, Lm2;->a:Lf4;

    .line 9
    .line 10
    new-instance v0, Lf4;

    .line 11
    .line 12
    const-string v1, "compositionLocalMap"

    .line 13
    .line 14
    invoke-direct {v0, v1}, Lf4;-><init>(Ljava/lang/String;)V

    .line 15
    .line 16
    .line 17
    new-instance v0, Lf4;

    .line 18
    .line 19
    const-string v1, "reference"

    .line 20
    .line 21
    invoke-direct {v0, v1}, Lf4;-><init>(Ljava/lang/String;)V

    .line 22
    .line 23
    .line 24
    sput-object v0, Lm2;->b:Lf4;

    .line 25
    .line 26
    new-instance v0, Ly0;

    .line 27
    .line 28
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 29
    .line 30
    .line 31
    sput-object v0, Lm2;->c:Ly0;

    .line 32
    .line 33
    new-instance v0, Lk3;

    .line 34
    .line 35
    const/4 v1, 0x0

    .line 36
    invoke-direct {v0, v1, v1, v1}, Lk3;-><init>(Ljava/lang/reflect/Method;Ljava/lang/reflect/Method;Ljava/lang/reflect/Method;)V

    .line 37
    .line 38
    .line 39
    sput-object v0, Lm2;->d:Lk3;

    .line 40
    .line 41
    return-void
.end method

.method public static a(Ljava/lang/Object;Ljava/lang/Object;)Z
    .registers 2

    .line 1
    if-nez p0, :cond_1

    .line 2
    .line 3
    if-nez p1, :cond_0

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

    .line 9
    :cond_1
    invoke-virtual {p0, p1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 10
    .line 11
    .line 12
    move-result p0

    .line 13
    return p0
.end method

.method public static final b(Ljava/lang/String;)V
    .registers 4

    .line 1
    new-instance v0, Ls0;

    .line 2
    .line 3
    new-instance v1, Ljava/lang/StringBuilder;

    .line 4
    .line 5
    const-string v2, "Compose Runtime internal error. Unexpected or incorrect use of the Compose internal runtime API ("

    .line 6
    .line 7
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 8
    .line 9
    .line 10
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 11
    .line 12
    .line 13
    const-string p0, "). Please report to Google or use https://goo.gle/compose-feedback"

    .line 14
    .line 15
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 16
    .line 17
    .line 18
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 19
    .line 20
    .line 21
    move-result-object p0

    .line 22
    invoke-direct {v0, p0}, Ls0;-><init>(Ljava/lang/String;)V

    .line 23
    .line 24
    .line 25
    throw v0
.end method

.method public static final c(Ljava/lang/String;)V
    .registers 4

    .line 1
    new-instance v0, Ls0;

    .line 2
    .line 3
    new-instance v1, Ljava/lang/StringBuilder;

    .line 4
    .line 5
    const-string v2, "Compose Runtime internal error. Unexpected or incorrect use of the Compose internal runtime API ("

    .line 6
    .line 7
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 8
    .line 9
    .line 10
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 11
    .line 12
    .line 13
    const-string p0, "). Please report to Google or use https://goo.gle/compose-feedback"

    .line 14
    .line 15
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 16
    .line 17
    .line 18
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 19
    .line 20
    .line 21
    move-result-object p0

    .line 22
    invoke-direct {v0, p0}, Ls0;-><init>(Ljava/lang/String;)V

    .line 23
    .line 24
    .line 25
    throw v0
.end method

.method public static final d(Ljava/util/ArrayList;I)I
    .registers 8

    .line 1
    invoke-virtual {p0}, Ljava/util/ArrayList;->size()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    const/4 v1, 0x1

    .line 6
    sub-int/2addr v0, v1

    .line 7
    const/4 v2, 0x0

    .line 8
    move v3, v2

    .line 9
    :goto_0
    if-gt v3, v0, :cond_4

    .line 10
    .line 11
    add-int v4, v3, v0

    .line 12
    .line 13
    ushr-int/2addr v4, v1

    .line 14
    invoke-virtual {p0, v4}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 15
    .line 16
    .line 17
    move-result-object v5

    .line 18
    check-cast v5, Ln2;

    .line 19
    .line 20
    iget v5, v5, Ln2;->b:I

    .line 21
    .line 22
    if-ge v5, p1, :cond_0

    .line 23
    .line 24
    const/4 v5, -0x1

    .line 25
    goto :goto_1

    .line 26
    :cond_0
    if-ne v5, p1, :cond_1

    .line 27
    .line 28
    move v5, v2

    .line 29
    goto :goto_1

    .line 30
    :cond_1
    move v5, v1

    .line 31
    :goto_1
    if-gez v5, :cond_2

    .line 32
    .line 33
    add-int/lit8 v3, v4, 0x1

    .line 34
    .line 35
    goto :goto_0

    .line 36
    :cond_2
    if-lez v5, :cond_3

    .line 37
    .line 38
    add-int/lit8 v0, v4, -0x1

    .line 39
    .line 40
    goto :goto_0

    .line 41
    :cond_3
    return v4

    .line 42
    :cond_4
    add-int/2addr v3, v1

    .line 43
    neg-int p0, v3

    .line 44
    return p0
.end method

.method public static final e(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 1
    instance-of v0, p0, Lz2;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    if-eqz v0, :cond_0

    .line 5
    .line 6
    move-object v0, p0

    .line 7
    check-cast v0, Lz2;

    .line 8
    .line 9
    goto :goto_0

    .line 10
    :cond_0
    move-object v0, v1

    .line 11
    :goto_0
    if-eqz v0, :cond_3

    .line 12
    .line 13
    iget-object v1, v0, Lz2;->b:Ljava/lang/Object;

    .line 14
    .line 15
    iget-object v0, v0, Lz2;->a:Ljava/lang/Object;

    .line 16
    .line 17
    invoke-virtual {v0, p1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 18
    .line 19
    .line 20
    move-result v2

    .line 21
    if-eqz v2, :cond_1

    .line 22
    .line 23
    invoke-static {v1, p2}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 24
    .line 25
    .line 26
    move-result v2

    .line 27
    if-eqz v2, :cond_1

    .line 28
    .line 29
    return-object p0

    .line 30
    :cond_1
    invoke-static {v0, p1, p2}, Lm2;->e(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object p0

    .line 34
    if-nez p0, :cond_2

    .line 35
    .line 36
    invoke-static {v1, p1, p2}, Lm2;->e(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 37
    .line 38
    .line 39
    move-result-object p0

    .line 40
    :cond_2
    return-object p0

    .line 41
    :cond_3
    return-object v1
.end method

.method public static final f(I)I
    .registers 2

    .line 1
    if-gez p0, :cond_0

    .line 2
    .line 3
    return p0

    .line 4
    :cond_0
    const/4 v0, 0x3

    .line 5
    if-ge p0, v0, :cond_1

    .line 6
    .line 7
    add-int/lit8 p0, p0, 0x1

    .line 8
    .line 9
    return p0

    .line 10
    :cond_1
    const/high16 v0, 0x40000000    # 2.0f

    .line 11
    .line 12
    if-ge p0, v0, :cond_2

    .line 13
    .line 14
    int-to-float p0, p0

    .line 15
    const/high16 v0, 0x3f400000    # 0.75f

    .line 16
    .line 17
    div-float/2addr p0, v0

    .line 18
    const/high16 v0, 0x3f800000    # 1.0f

    .line 19
    .line 20
    add-float/2addr p0, v0

    .line 21
    float-to-int p0, p0

    .line 22
    return p0

    .line 23
    :cond_2
    const p0, 0x7fffffff

    .line 24
    .line 25
    .line 26
    return p0
.end method

.method public static g(Lh6;ILh6;ZZZ)Ljava/util/List;
    .registers 30

    move-object/from16 v0, p0

    move/from16 v1, p1

    move-object/from16 v2, p2

    .line 1
    invoke-virtual/range {p0 .. p1}, Lh6;->q(I)I

    move-result v3

    add-int v4, v1, v3

    .line 2
    iget-object v5, v0, Lh6;->b:[I

    invoke-virtual/range {p0 .. p1}, Lh6;->p(I)I

    move-result v6

    invoke-virtual {v0, v5, v6}, Lh6;->f([II)I

    move-result v5

    .line 3
    iget-object v6, v0, Lh6;->b:[I

    invoke-virtual {v0, v4}, Lh6;->p(I)I

    move-result v7

    invoke-virtual {v0, v6, v7}, Lh6;->f([II)I

    move-result v6

    sub-int v7, v6, v5

    const/4 v9, 0x1

    if-ltz v1, :cond_0

    .line 4
    iget-object v10, v0, Lh6;->b:[I

    invoke-virtual/range {p0 .. p1}, Lh6;->p(I)I

    move-result v11

    mul-int/lit8 v11, v11, 0x5

    add-int/2addr v11, v9

    .line 5
    aget v10, v10, v11

    const/high16 v11, 0xc000000

    and-int/2addr v10, v11

    if-eqz v10, :cond_0

    move v10, v9

    goto :goto_0

    :cond_0
    const/4 v10, 0x0

    .line 6
    :goto_0
    invoke-virtual {v2, v3}, Lh6;->s(I)V

    .line 7
    iget v11, v2, Lh6;->t:I

    .line 8
    invoke-virtual {v2, v7, v11}, Lh6;->t(II)V

    .line 9
    iget v11, v0, Lh6;->g:I

    if-ge v11, v4, :cond_1

    .line 10
    invoke-virtual {v0, v4}, Lh6;->v(I)V

    .line 11
    :cond_1
    iget v11, v0, Lh6;->k:I

    if-ge v11, v6, :cond_2

    .line 12
    invoke-virtual {v0, v6, v4}, Lh6;->w(II)V

    .line 13
    :cond_2
    iget-object v11, v2, Lh6;->b:[I

    .line 14
    iget v12, v2, Lh6;->t:I

    .line 15
    iget-object v13, v0, Lh6;->b:[I

    mul-int/lit8 v14, v12, 0x5

    mul-int/lit8 v15, v1, 0x5

    mul-int/lit8 v8, v4, 0x5

    .line 16
    invoke-static {v13, v11, v14, v15, v8}, Li;->n([I[IIII)V

    .line 17
    iget-object v8, v2, Lh6;->c:[Ljava/lang/Object;

    .line 18
    iget v13, v2, Lh6;->i:I

    .line 19
    iget-object v15, v0, Lh6;->c:[Ljava/lang/Object;

    .line 20
    invoke-static {v15, v8, v13, v5, v6}, Li;->o([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 21
    iget v6, v2, Lh6;->v:I

    add-int/lit8 v14, v14, 0x2

    .line 22
    aput v6, v11, v14

    sub-int v14, v12, v1

    add-int v15, v12, v3

    .line 23
    invoke-virtual {v2, v11, v12}, Lh6;->f([II)I

    move-result v16

    sub-int v16, v13, v16

    move/from16 v17, v9

    .line 24
    iget v9, v2, Lh6;->m:I

    move/from16 v18, v9

    .line 25
    iget v9, v2, Lh6;->l:I

    .line 26
    array-length v8, v8

    move/from16 v19, v10

    move/from16 v10, v18

    move/from16 v18, v13

    move v13, v12

    :goto_1
    if-ge v13, v15, :cond_6

    if-eq v13, v12, :cond_3

    mul-int/lit8 v20, v13, 0x5

    add-int/lit8 v20, v20, 0x2

    .line 27
    aget v21, v11, v20

    add-int v21, v21, v14

    .line 28
    aput v21, v11, v20

    .line 29
    :cond_3
    invoke-virtual {v2, v11, v13}, Lh6;->f([II)I

    move-result v20

    move/from16 v21, v14

    add-int v14, v20, v16

    move/from16 v20, v15

    if-ge v10, v13, :cond_4

    const/4 v15, 0x0

    goto :goto_2

    .line 30
    :cond_4
    iget v15, v2, Lh6;->k:I

    .line 31
    :goto_2
    invoke-static {v14, v15, v9, v8}, Lh6;->h(IIII)I

    move-result v14

    mul-int/lit8 v15, v13, 0x5

    add-int/lit8 v15, v15, 0x4

    .line 32
    aput v14, v11, v15

    if-ne v13, v10, :cond_5

    add-int/lit8 v10, v10, 0x1

    :cond_5
    add-int/lit8 v13, v13, 0x1

    move/from16 v15, v20

    move/from16 v14, v21

    goto :goto_1

    :cond_6
    move/from16 v21, v14

    move/from16 v20, v15

    .line 33
    iput v10, v2, Lh6;->m:I

    .line 34
    iget-object v8, v0, Lh6;->d:Ljava/util/ArrayList;

    .line 35
    invoke-virtual {v0}, Lh6;->o()I

    move-result v9

    .line 36
    invoke-static {v8, v1, v9}, Lf;->j(Ljava/util/ArrayList;II)I

    move-result v8

    .line 37
    iget-object v9, v0, Lh6;->d:Ljava/util/ArrayList;

    .line 38
    invoke-virtual {v0}, Lh6;->o()I

    move-result v10

    .line 39
    invoke-static {v9, v4, v10}, Lf;->j(Ljava/util/ArrayList;II)I

    move-result v4

    if-ge v8, v4, :cond_8

    .line 40
    iget-object v9, v0, Lh6;->d:Ljava/util/ArrayList;

    .line 41
    new-instance v10, Ljava/util/ArrayList;

    sub-int v13, v4, v8

    invoke-direct {v10, v13}, Ljava/util/ArrayList;-><init>(I)V

    move v13, v8

    :goto_3
    if-ge v13, v4, :cond_7

    .line 42
    invoke-virtual {v9, v13}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    move-result-object v14

    check-cast v14, Le;

    .line 43
    iget v15, v14, Le;->a:I

    add-int v15, v15, v21

    .line 44
    iput v15, v14, Le;->a:I

    .line 45
    invoke-virtual {v10, v14}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    add-int/lit8 v13, v13, 0x1

    goto :goto_3

    .line 46
    :cond_7
    iget-object v13, v2, Lh6;->d:Ljava/util/ArrayList;

    .line 47
    iget v14, v2, Lh6;->t:I

    .line 48
    invoke-virtual {v2}, Lh6;->o()I

    move-result v15

    .line 49
    invoke-static {v13, v14, v15}, Lf;->j(Ljava/util/ArrayList;II)I

    move-result v13

    .line 50
    iget-object v14, v2, Lh6;->d:Ljava/util/ArrayList;

    .line 51
    invoke-virtual {v14, v13, v10}, Ljava/util/ArrayList;->addAll(ILjava/util/Collection;)Z

    .line 52
    invoke-virtual {v9, v8, v4}, Ljava/util/ArrayList;->subList(II)Ljava/util/List;

    move-result-object v4

    invoke-interface {v4}, Ljava/util/List;->clear()V

    goto :goto_4

    .line 53
    :cond_8
    sget-object v10, Lo1;->a:Lo1;

    .line 54
    :goto_4
    invoke-interface {v10}, Ljava/util/Collection;->isEmpty()Z

    move-result v4

    if-nez v4, :cond_a

    .line 55
    iget-object v4, v0, Lh6;->e:Ljava/util/HashMap;

    .line 56
    iget-object v8, v2, Lh6;->e:Ljava/util/HashMap;

    if-eqz v4, :cond_a

    if-eqz v8, :cond_a

    .line 57
    invoke-interface {v10}, Ljava/util/List;->size()I

    move-result v9

    const/4 v13, 0x0

    :goto_5
    if-ge v13, v9, :cond_a

    .line 58
    invoke-interface {v10, v13}, Ljava/util/List;->get(I)Ljava/lang/Object;

    move-result-object v14

    .line 59
    check-cast v14, Le;

    .line 60
    invoke-virtual {v4, v14}, Ljava/util/HashMap;->get(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v15

    check-cast v15, Ld2;

    if-eqz v15, :cond_9

    .line 61
    invoke-virtual {v4, v14}, Ljava/util/HashMap;->remove(Ljava/lang/Object;)Ljava/lang/Object;

    .line 62
    invoke-virtual {v8, v14, v15}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    :cond_9
    add-int/lit8 v13, v13, 0x1

    goto :goto_5

    .line 63
    :cond_a
    iget v4, v2, Lh6;->v:I

    .line 64
    iget-object v8, v2, Lh6;->e:Ljava/util/HashMap;

    if-eqz v8, :cond_b

    .line 65
    invoke-virtual {v2, v6}, Lh6;->G(I)Le;

    move-result-object v13

    if-eqz v13, :cond_b

    invoke-virtual {v8, v13}, Ljava/util/HashMap;->get(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v8

    check-cast v8, Ld2;

    goto :goto_6

    :cond_b
    const/4 v8, 0x0

    :goto_6
    if-eqz v8, :cond_13

    add-int/lit8 v4, v4, 0x1

    .line 66
    iget v13, v2, Lh6;->t:I

    const/4 v15, -0x1

    :goto_7
    if-ge v4, v13, :cond_c

    .line 67
    iget-object v15, v2, Lh6;->b:[I

    mul-int/lit8 v16, v4, 0x5

    add-int/lit8 v16, v16, 0x3

    .line 68
    aget v15, v15, v16

    add-int/2addr v15, v4

    move/from16 v23, v15

    move v15, v4

    move/from16 v4, v23

    goto :goto_7

    .line 69
    :cond_c
    iget-object v4, v8, Ld2;->a:Ljava/util/ArrayList;

    if-nez v4, :cond_d

    new-instance v4, Ljava/util/ArrayList;

    invoke-direct {v4}, Ljava/util/ArrayList;-><init>()V

    iput-object v4, v8, Ld2;->a:Ljava/util/ArrayList;

    :cond_d
    if-ltz v15, :cond_12

    .line 70
    invoke-virtual {v2, v15}, Lh6;->G(I)Le;

    move-result-object v8

    if-eqz v8, :cond_12

    .line 71
    invoke-virtual {v4}, Ljava/util/ArrayList;->size()I

    move-result v15

    const/4 v9, 0x0

    const/16 v16, 0x0

    :goto_8
    if-ge v9, v15, :cond_11

    .line 72
    invoke-virtual {v4, v9}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    move-result-object v14

    .line 73
    invoke-static {v14, v8}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v22

    if-nez v22, :cond_f

    move/from16 v22, v9

    .line 74
    instance-of v9, v14, Ld2;

    if-eqz v9, :cond_e

    check-cast v14, Ld2;

    invoke-virtual {v14, v8}, Ld2;->a(Le;)Z

    move-result v9

    if-nez v9, :cond_10

    :cond_e
    add-int/lit8 v9, v22, 0x1

    goto :goto_8

    :cond_f
    move/from16 v22, v9

    :cond_10
    move/from16 v14, v22

    goto :goto_9

    :cond_11
    const/4 v14, -0x1

    goto :goto_9

    :cond_12
    const/16 v16, 0x0

    const/4 v14, 0x0

    .line 75
    :goto_9
    invoke-virtual {v2, v13}, Lh6;->b(I)Le;

    move-result-object v8

    invoke-virtual {v4, v14, v8}, Ljava/util/ArrayList;->add(ILjava/lang/Object;)V

    goto :goto_a

    :cond_13
    const/16 v16, 0x0

    .line 76
    :goto_a
    iget-object v4, v0, Lh6;->b:[I

    invoke-virtual {v0, v4, v1}, Lh6;->x([II)I

    move-result v4

    if-nez p5, :cond_14

    const/4 v8, 0x0

    goto :goto_c

    :cond_14
    if-eqz p3, :cond_18

    if-ltz v4, :cond_15

    move/from16 v8, v17

    goto :goto_b

    :cond_15
    const/4 v8, 0x0

    :goto_b
    if-eqz v8, :cond_16

    .line 77
    invoke-virtual {v0}, Lh6;->E()V

    .line 78
    iget v3, v0, Lh6;->t:I

    sub-int/2addr v4, v3

    .line 79
    invoke-virtual {v0, v4}, Lh6;->a(I)V

    .line 80
    invoke-virtual {v0}, Lh6;->E()V

    .line 81
    :cond_16
    iget v3, v0, Lh6;->t:I

    sub-int/2addr v1, v3

    .line 82
    invoke-virtual {v0, v1}, Lh6;->a(I)V

    .line 83
    invoke-virtual {v0}, Lh6;->z()Z

    move-result v1

    if-eqz v8, :cond_17

    .line 84
    invoke-virtual {v0}, Lh6;->C()V

    .line 85
    invoke-virtual {v0}, Lh6;->i()V

    .line 86
    invoke-virtual {v0}, Lh6;->C()V

    .line 87
    invoke-virtual {v0}, Lh6;->i()V

    :cond_17
    move v8, v1

    goto :goto_c

    .line 88
    :cond_18
    invoke-virtual {v0, v1, v3}, Lh6;->A(II)Z

    move-result v8

    add-int/lit8 v1, v1, -0x1

    .line 89
    invoke-virtual {v0, v5, v7, v1}, Lh6;->B(III)V

    :goto_c
    if-nez v8, :cond_1c

    .line 90
    iget v0, v2, Lh6;->o:I

    .line 91
    invoke-static {v11, v12}, Lf;->i([II)Z

    move-result v1

    if-eqz v1, :cond_19

    move/from16 v9, v17

    goto :goto_d

    .line 92
    :cond_19
    invoke-static {v11, v12}, Lf;->k([II)I

    move-result v9

    :goto_d
    add-int/2addr v0, v9

    .line 93
    iput v0, v2, Lh6;->o:I

    if-eqz p4, :cond_1a

    move/from16 v12, v20

    .line 94
    iput v12, v2, Lh6;->t:I

    add-int v13, v18, v7

    .line 95
    iput v13, v2, Lh6;->i:I

    :cond_1a
    if-eqz v19, :cond_1b

    .line 96
    invoke-virtual {v2, v6}, Lh6;->I(I)V

    :cond_1b
    return-object v10

    .line 97
    :cond_1c
    const-string v0, "Unexpectedly removed anchors"

    .line 98
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    throw v16
.end method

.method public static h(Lg1;Lg1;)Lg1;
    .registers 4

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    sget-object v0, Lm1;->a:Lm1;

    .line 5
    .line 6
    if-ne p1, v0, :cond_0

    .line 7
    .line 8
    return-object p0

    .line 9
    :cond_0
    new-instance v0, Lz;

    .line 10
    .line 11
    const/4 v1, 0x5

    .line 12
    invoke-direct {v0, v1}, Lz;-><init>(B)V

    .line 13
    .line 14
    .line 15
    invoke-interface {p1, p0, v0}, Lg1;->e(Ljava/lang/Object;Lu1;)Ljava/lang/Object;

    .line 16
    .line 17
    .line 18
    move-result-object p0

    .line 19
    check-cast p0, Lg1;

    .line 20
    .line 21
    return-object p0
.end method

.method public static final i(Lh6;)V
    .registers 5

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
    invoke-virtual {p0, v1, v0}, Lh6;->f([II)I

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    iget-object v1, p0, Lh6;->b:[I

    .line 14
    .line 15
    iget v2, p0, Lh6;->t:I

    .line 16
    .line 17
    invoke-virtual {p0, v2}, Lh6;->q(I)I

    .line 18
    .line 19
    .line 20
    move-result v3

    .line 21
    add-int/2addr v3, v2

    .line 22
    invoke-virtual {p0, v3}, Lh6;->p(I)I

    .line 23
    .line 24
    .line 25
    move-result v2

    .line 26
    invoke-virtual {p0, v1, v2}, Lh6;->f([II)I

    .line 27
    .line 28
    .line 29
    move-result v1

    .line 30
    :goto_0
    if-ge v0, v1, :cond_1

    .line 31
    .line 32
    iget-object v2, p0, Lh6;->c:[Ljava/lang/Object;

    .line 33
    .line 34
    invoke-virtual {p0, v0}, Lh6;->g(I)I

    .line 35
    .line 36
    .line 37
    move-result v3

    .line 38
    aget-object v2, v2, v3

    .line 39
    .line 40
    instance-of v3, v2, Lo5;

    .line 41
    .line 42
    if-eqz v3, :cond_0

    .line 43
    .line 44
    check-cast v2, Lo5;

    .line 45
    .line 46
    invoke-virtual {v2}, Lo5;->c()V

    .line 47
    .line 48
    .line 49
    :cond_0
    add-int/lit8 v0, v0, 0x1

    .line 50
    .line 51
    goto :goto_0

    .line 52
    :cond_1
    invoke-virtual {p0}, Lh6;->z()Z

    .line 53
    .line 54
    .line 55
    return-void
.end method

.method public static final j(Ljava/util/ArrayList;II)V
    .registers 4

    .line 1
    invoke-static {p0, p1}, Lm2;->d(Ljava/util/ArrayList;I)I

    .line 2
    .line 3
    .line 4
    move-result p1

    .line 5
    if-gez p1, :cond_0

    .line 6
    .line 7
    add-int/lit8 p1, p1, 0x1

    .line 8
    .line 9
    neg-int p1, p1

    .line 10
    :cond_0
    :goto_0
    invoke-virtual {p0}, Ljava/util/ArrayList;->size()I

    .line 11
    .line 12
    .line 13
    move-result v0

    .line 14
    if-ge p1, v0, :cond_1

    .line 15
    .line 16
    invoke-virtual {p0, p1}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 17
    .line 18
    .line 19
    move-result-object v0

    .line 20
    check-cast v0, Ln2;

    .line 21
    .line 22
    iget v0, v0, Ln2;->b:I

    .line 23
    .line 24
    if-ge v0, p2, :cond_1

    .line 25
    .line 26
    invoke-virtual {p0, p1}, Ljava/util/ArrayList;->remove(I)Ljava/lang/Object;

    .line 27
    .line 28
    .line 29
    goto :goto_0

    .line 30
    :cond_1
    return-void
.end method

.method public static final k(Z)V
    .registers 1

    .line 1
    if-eqz p0, :cond_0

    .line 2
    .line 3
    return-void

    .line 4
    :cond_0
    const-string p0, "Check failed"

    .line 5
    .line 6
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 7
    .line 8
    .line 9
    const/4 p0, 0x0

    .line 10
    throw p0
.end method

.method public static l(Ljava/lang/RuntimeException;Ljava/lang/String;)V
    .registers 7

    .line 1
    invoke-virtual {p0}, Ljava/lang/Throwable;->getStackTrace()[Ljava/lang/StackTraceElement;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    array-length v1, v0

    .line 6
    const/4 v2, -0x1

    .line 7
    const/4 v3, 0x0

    .line 8
    :goto_0
    if-ge v3, v1, :cond_1

    .line 9
    .line 10
    aget-object v4, v0, v3

    .line 11
    .line 12
    invoke-virtual {v4}, Ljava/lang/StackTraceElement;->getClassName()Ljava/lang/String;

    .line 13
    .line 14
    .line 15
    move-result-object v4

    .line 16
    invoke-virtual {p1, v4}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    .line 17
    .line 18
    .line 19
    move-result v4

    .line 20
    if-eqz v4, :cond_0

    .line 21
    .line 22
    move v2, v3

    .line 23
    :cond_0
    add-int/lit8 v3, v3, 0x1

    .line 24
    .line 25
    goto :goto_0

    .line 26
    :cond_1
    add-int/lit8 v2, v2, 0x1

    .line 27
    .line 28
    invoke-static {v0, v2, v1}, Ljava/util/Arrays;->copyOfRange([Ljava/lang/Object;II)[Ljava/lang/Object;

    .line 29
    .line 30
    .line 31
    move-result-object p1

    .line 32
    check-cast p1, [Ljava/lang/StackTraceElement;

    .line 33
    .line 34
    invoke-virtual {p0, p1}, Ljava/lang/Throwable;->setStackTrace([Ljava/lang/StackTraceElement;)V

    .line 35
    .line 36
    .line 37
    return-void
.end method

.method public static m(I)Lj2;
    .registers 4

    .line 1
    const/high16 v0, -0x80000000

    .line 2
    .line 3
    if-gt p0, v0, :cond_0

    .line 4
    .line 5
    sget-object p0, Lj2;->d:Lj2;

    .line 6
    .line 7
    return-object p0

    .line 8
    :cond_0
    new-instance v0, Lj2;

    .line 9
    .line 10
    const/4 v1, 0x1

    .line 11
    sub-int/2addr p0, v1

    .line 12
    const/4 v2, 0x0

    .line 13
    invoke-direct {v0, v2, p0, v1}, Lj2;-><init>(III)V

    .line 14
    .line 15
    .line 16
    return-object v0
.end method
