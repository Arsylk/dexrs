.class public final Lg6;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Ljava/lang/Iterable;
.implements Lb3;


# instance fields
.field public final a:Lf6;

.field public final b:I

.field public final c:I


# direct methods
.method public constructor <init>(Lf6;II)V
    .registers 4

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lg6;->a:Lf6;

    .line 5
    .line 6
    iput p2, p0, Lg6;->b:I

    .line 7
    .line 8
    iput p3, p0, Lg6;->c:I

    .line 9
    .line 10
    return-void
.end method


# virtual methods
.method public final iterator()Ljava/util/Iterator;
    .registers 6

    .line 1
    iget-object v0, p0, Lg6;->a:Lf6;

    .line 2
    .line 3
    iget v1, v0, Lf6;->g:I

    .line 4
    .line 5
    iget v2, p0, Lg6;->c:I

    .line 6
    .line 7
    if-ne v1, v2, :cond_4

    .line 8
    .line 9
    iget-object v1, v0, Lf6;->i:Ljava/util/HashMap;

    .line 10
    .line 11
    const/4 v2, 0x0

    .line 12
    iget p0, p0, Lg6;->b:I

    .line 13
    .line 14
    if-eqz v1, :cond_2

    .line 15
    .line 16
    iget-boolean v3, v0, Lf6;->f:Z

    .line 17
    .line 18
    if-nez v3, :cond_1

    .line 19
    .line 20
    if-ltz p0, :cond_0

    .line 21
    .line 22
    iget v3, v0, Lf6;->b:I

    .line 23
    .line 24
    if-ge p0, v3, :cond_0

    .line 25
    .line 26
    iget-object v4, v0, Lf6;->h:Ljava/util/ArrayList;

    .line 27
    .line 28
    invoke-static {v4, p0, v3}, Lf;->m(Ljava/util/ArrayList;II)I

    .line 29
    .line 30
    .line 31
    move-result v3

    .line 32
    if-ltz v3, :cond_0

    .line 33
    .line 34
    invoke-virtual {v4, v3}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 35
    .line 36
    .line 37
    move-result-object v3

    .line 38
    check-cast v3, Le;

    .line 39
    .line 40
    goto :goto_0

    .line 41
    :cond_0
    move-object v3, v2

    .line 42
    :goto_0
    if-eqz v3, :cond_2

    .line 43
    .line 44
    invoke-virtual {v1, v3}, Ljava/util/HashMap;->get(Ljava/lang/Object;)Ljava/lang/Object;

    .line 45
    .line 46
    .line 47
    move-result-object v1

    .line 48
    move-object v2, v1

    .line 49
    check-cast v2, Ld2;

    .line 50
    .line 51
    goto :goto_1

    .line 52
    :cond_1
    const-string p0, "use active SlotWriter to crate an anchor for location instead"

    .line 53
    .line 54
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 55
    .line 56
    .line 57
    throw v2

    .line 58
    :cond_2
    :goto_1
    if-eqz v2, :cond_3

    .line 59
    .line 60
    new-instance v1, Ls6;

    .line 61
    .line 62
    new-instance v3, Lf;

    .line 63
    .line 64
    invoke-direct {v3}, Ljava/lang/Object;-><init>()V

    .line 65
    .line 66
    .line 67
    invoke-direct {v1, v0, p0, v2, v3}, Ls6;-><init>(Lf6;ILd2;Lf;)V

    .line 68
    .line 69
    .line 70
    return-object v1

    .line 71
    :cond_3
    new-instance v1, Lc2;

    .line 72
    .line 73
    add-int/lit8 v2, p0, 0x1

    .line 74
    .line 75
    iget-object v3, v0, Lf6;->a:[I

    .line 76
    .line 77
    mul-int/lit8 v4, p0, 0x5

    .line 78
    .line 79
    add-int/lit8 v4, v4, 0x3

    .line 80
    .line 81
    aget v3, v3, v4

    .line 82
    .line 83
    add-int/2addr v3, p0

    .line 84
    invoke-direct {v1, v0, v2, v3}, Lc2;-><init>(Lf6;II)V

    .line 85
    .line 86
    .line 87
    return-object v1

    .line 88
    :cond_4
    new-instance p0, Ljava/util/ConcurrentModificationException;

    .line 89
    .line 90
    invoke-direct {p0}, Ljava/util/ConcurrentModificationException;-><init>()V

    .line 91
    .line 92
    .line 93
    throw p0
.end method
