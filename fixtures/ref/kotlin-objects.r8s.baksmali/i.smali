.class public abstract Li;
.super Ljava/lang/Object;
.source "r8-map-id-a45d921e81728e4637b3abb5664c5405e72bdcffef70e2ab7e11ee69522300e1"


# static fields
.field public static final a:Ljava/util/LinkedHashMap;

.field public static final b:I

.field public static final c:Ljava/util/ArrayList;


# direct methods
.method static constructor <clinit>()V
    .registers 6

    .line 1
    new-instance v0, Ljava/util/ArrayList;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    .line 4
    .line 5
    .line 6
    sput-object v0, Li;->c:Ljava/util/ArrayList;

    .line 7
    .line 8
    const-string v1, "first"

    .line 9
    .line 10
    invoke-virtual {v0, v1}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 11
    .line 12
    .line 13
    const/4 v0, 0x1

    .line 14
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 15
    .line 16
    .line 17
    move-result-object v0

    .line 18
    new-instance v1, Lu;

    .line 19
    .line 20
    const-string v2, "a"

    .line 21
    .line 22
    invoke-direct {v1, v2, v0}, Lu;-><init>(Ljava/lang/String;Ljava/lang/Integer;)V

    .line 23
    .line 24
    .line 25
    const/4 v0, 0x2

    .line 26
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 27
    .line 28
    .line 29
    move-result-object v2

    .line 30
    new-instance v3, Lu;

    .line 31
    .line 32
    const-string v4, "b"

    .line 33
    .line 34
    invoke-direct {v3, v4, v2}, Lu;-><init>(Ljava/lang/String;Ljava/lang/Integer;)V

    .line 35
    .line 36
    .line 37
    filled-new-array {v1, v3}, [Lu;

    .line 38
    .line 39
    .line 40
    move-result-object v1

    .line 41
    new-instance v2, Ljava/util/LinkedHashMap;

    .line 42
    .line 43
    const/4 v3, 0x3

    .line 44
    invoke-direct {v2, v3}, Ljava/util/LinkedHashMap;-><init>(I)V

    .line 45
    .line 46
    .line 47
    const/4 v3, 0x0

    .line 48
    :goto_0
    if-ge v3, v0, :cond_0

    .line 49
    .line 50
    aget-object v4, v1, v3

    .line 51
    .line 52
    iget-object v5, v4, Lu;->a:Ljava/lang/String;

    .line 53
    .line 54
    iget-object v4, v4, Lu;->b:Ljava/lang/Integer;

    .line 55
    .line 56
    invoke-interface {v2, v5, v4}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 57
    .line 58
    .line 59
    add-int/lit8 v3, v3, 0x1

    .line 60
    .line 61
    goto :goto_0

    .line 62
    :cond_0
    sput-object v2, Li;->a:Ljava/util/LinkedHashMap;

    .line 63
    .line 64
    sget-object v0, Li;->c:Ljava/util/ArrayList;

    .line 65
    .line 66
    const-string v1, "second"

    .line 67
    .line 68
    invoke-virtual {v0, v1}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 69
    .line 70
    .line 71
    invoke-interface {v2}, Ljava/util/Map;->size()I

    .line 72
    .line 73
    .line 74
    move-result v0

    .line 75
    sput v0, Li;->b:I

    .line 76
    .line 77
    return-void
.end method
