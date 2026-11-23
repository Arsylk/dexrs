.class public final Ls6;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Ljava/util/Iterator;
.implements Lb3;


# instance fields
.field public final a:Lf6;

.field public final b:I

.field public final c:Ld2;

.field public final d:I

.field public e:I


# direct methods
.method public constructor <init>(Lf6;ILd2;Lf;)V
    .registers 5

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Ls6;->a:Lf6;

    .line 5
    .line 6
    iput p2, p0, Ls6;->b:I

    .line 7
    .line 8
    iput-object p3, p0, Ls6;->c:Ld2;

    .line 9
    .line 10
    iget p1, p1, Lf6;->g:I

    .line 11
    .line 12
    iput p1, p0, Ls6;->d:I

    .line 13
    .line 14
    return-void
.end method


# virtual methods
.method public final hasNext()Z
    .registers 2

    .line 1
    iget-object v0, p0, Ls6;->c:Ld2;

    .line 2
    .line 3
    iget-object v0, v0, Ld2;->a:Ljava/util/ArrayList;

    .line 4
    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    iget p0, p0, Ls6;->e:I

    .line 8
    .line 9
    invoke-virtual {v0}, Ljava/util/ArrayList;->size()I

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    if-ge p0, v0, :cond_0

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

.method public final next()Ljava/lang/Object;
    .registers 5

    .line 1
    iget-object v0, p0, Ls6;->c:Ld2;

    .line 2
    .line 3
    iget-object v0, v0, Ld2;->a:Ljava/util/ArrayList;

    .line 4
    .line 5
    const/4 v1, 0x0

    .line 6
    if-eqz v0, :cond_0

    .line 7
    .line 8
    iget v2, p0, Ls6;->e:I

    .line 9
    .line 10
    add-int/lit8 v3, v2, 0x1

    .line 11
    .line 12
    iput v3, p0, Ls6;->e:I

    .line 13
    .line 14
    invoke-virtual {v0, v2}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 15
    .line 16
    .line 17
    move-result-object v0

    .line 18
    goto :goto_0

    .line 19
    :cond_0
    move-object v0, v1

    .line 20
    :goto_0
    instance-of v2, v0, Le;

    .line 21
    .line 22
    iget-object v3, p0, Ls6;->a:Lf6;

    .line 23
    .line 24
    if-eqz v2, :cond_1

    .line 25
    .line 26
    new-instance v1, Lg6;

    .line 27
    .line 28
    check-cast v0, Le;

    .line 29
    .line 30
    iget v0, v0, Le;->a:I

    .line 31
    .line 32
    iget p0, p0, Ls6;->d:I

    .line 33
    .line 34
    invoke-direct {v1, v3, v0, p0}, Lg6;-><init>(Lf6;II)V

    .line 35
    .line 36
    .line 37
    return-object v1

    .line 38
    :cond_1
    instance-of v2, v0, Ld2;

    .line 39
    .line 40
    if-eqz v2, :cond_2

    .line 41
    .line 42
    new-instance v1, Lt6;

    .line 43
    .line 44
    check-cast v0, Ld2;

    .line 45
    .line 46
    new-instance v2, Lf;

    .line 47
    .line 48
    invoke-direct {v2}, Ljava/lang/Object;-><init>()V

    .line 49
    .line 50
    .line 51
    iget p0, p0, Ls6;->b:I

    .line 52
    .line 53
    invoke-direct {v1, v3, p0, v0, v2}, Lt6;-><init>(Lf6;ILd2;Lf;)V

    .line 54
    .line 55
    .line 56
    return-object v1

    .line 57
    :cond_2
    const-string p0, "Unexpected group information structure"

    .line 58
    .line 59
    invoke-static {p0}, Lm2;->c(Ljava/lang/String;)V

    .line 60
    .line 61
    .line 62
    throw v1
.end method

.method public final remove()V
    .registers 2

    .line 1
    new-instance p0, Ljava/lang/UnsupportedOperationException;

    .line 2
    .line 3
    const-string v0, "Operation is not supported for read-only collection"

    .line 4
    .line 5
    invoke-direct {p0, v0}, Ljava/lang/UnsupportedOperationException;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    throw p0
.end method
