.class public Lfx/java/inner/Inner;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/inner/Inner$In;,
        Lfx/java/inner/Inner$Op;,
        Lfx/java/inner/Inner$Nested;
    }
.end annotation


# static fields
.field private static tag:Ljava/lang/String; = "outer"


# instance fields
.field private secret:I


# direct methods
.method public static synthetic $r8$lambda$AWvSMy9H7g2WfHAXUVXQwDQuzZU(Ljava/lang/Integer;)[I
    .registers 1

    invoke-static {p0}, Lfx/java/inner/Inner;->lambda$arrayConstructorRef$0(Ljava/lang/Integer;)[I

    move-result-object p0

    return-object p0
.end method

.method public static synthetic $r8$lambda$BmBl5z5Gck5NI0LhuMz30uohMhM()Ljava/lang/String;
    .registers 1

    invoke-static {}, Lfx/java/inner/Inner;->tagOf()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static synthetic $r8$lambda$SseuJU-AOOBgF69222ol1w0jKgU(Lfx/java/inner/Inner;II)I
    .registers 3

    invoke-direct {p0, p1, p2}, Lfx/java/inner/Inner;->lambda$lambda$0(II)I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$_kbHk0f-opJD0YIsndGhgulkbHU(Lfx/java/inner/Inner;)I
    .registers 1

    invoke-direct {p0}, Lfx/java/inner/Inner;->priv()I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$pWwDrkYHfGyrlfN24RQB2ctHp7Y(Lfx/java/inner/Inner;)I
    .registers 1

    invoke-direct {p0}, Lfx/java/inner/Inner;->priv()I

    move-result p0

    return p0
.end method

.method public static synthetic $r8$lambda$vKIie_JCH1WxaS8chPS3sgwihXA(Lfx/java/inner/Inner;)V
    .registers 1

    invoke-direct {p0}, Lfx/java/inner/Inner;->lambda$mutating$0()V

    return-void
.end method

.method public static synthetic $r8$lambda$wFS4eazzklZwoxSGXI8BSsWNKeM(I)I
    .registers 1

    invoke-static {p0}, Lfx/java/inner/Inner;->lambda$nonCapturing$0(I)I

    move-result p0

    return p0
.end method

.method public static bridge synthetic -$$Nest$fgetsecret(Lfx/java/inner/Inner;)I
    .registers 1

    iget p0, p0, Lfx/java/inner/Inner;->secret:I

    return p0
.end method

.method public static bridge synthetic -$$Nest$fputsecret(Lfx/java/inner/Inner;I)V
    .registers 2

    iput p1, p0, Lfx/java/inner/Inner;->secret:I

    return-void
.end method

.method public static bridge synthetic -$$Nest$mpriv(Lfx/java/inner/Inner;)I
    .registers 1

    invoke-direct {p0}, Lfx/java/inner/Inner;->priv()I

    move-result p0

    return p0
.end method

.method public static bridge synthetic -$$Nest$sfgettag()Ljava/lang/String;
    .registers 1

    sget-object v0, Lfx/java/inner/Inner;->tag:Ljava/lang/String;

    return-object v0
.end method

.method public static bridge synthetic -$$Nest$sfputtag()V
    .registers 1

    const-string v0, "changed"

    sput-object v0, Lfx/java/inner/Inner;->tag:Ljava/lang/String;

    return-void
.end method

.method public constructor <init>()V
    .registers 2

    .line 7
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    const/4 v0, 0x7

    .line 9
    iput v0, p0, Lfx/java/inner/Inner;->secret:I

    return-void
.end method

.method public static arrayConstructorRef()Ljava/util/function/Function;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Function<",
            "Ljava/lang/Integer;",
            "[I>;"
        }
    .end annotation

    .line 130
    new-instance v0, Lfx/java/inner/Inner$3;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/java/inner/Inner$3;-><init>(B)V

    return-object v0
.end method

.method public static constructorRef()Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Supplier<",
            "Lfx/java/inner/Inner;",
            ">;"
        }
    .end annotation

    .line 126
    new-instance v0, Lfx/java/inner/Inner$6;

    const/4 v1, 0x1

    invoke-direct {v0, v1}, Lfx/java/inner/Inner$6;-><init>(B)V

    return-object v0
.end method

.method private static synthetic lambda$arrayConstructorRef$0(Ljava/lang/Integer;)[I
    .registers 1

    .line 130
    invoke-virtual {p0}, Ljava/lang/Integer;->intValue()I

    move-result p0

    new-array p0, p0, [I

    return-object p0
.end method

.method private synthetic lambda$lambda$0(II)I
    .registers 3

    sub-int/2addr p2, p1

    .line 99
    iget p0, p0, Lfx/java/inner/Inner;->secret:I

    add-int/2addr p2, p0

    return p2
.end method

.method private synthetic lambda$mutating$0()V
    .registers 2

    .line 109
    iget v0, p0, Lfx/java/inner/Inner;->secret:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/inner/Inner;->secret:I

    return-void
.end method

.method private static synthetic lambda$nonCapturing$0(I)I
    .registers 1

    add-int/lit8 p0, p0, 0x1

    return p0
.end method

.method public static nonCapturing()Lfx/java/inner/Inner$Op;
    .registers 1

    .line 104
    new-instance v0, Lfx/java/inner/Inner$0;

    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    return-object v0
.end method

.method private priv()I
    .registers 1

    .line 13
    iget p0, p0, Lfx/java/inner/Inner;->secret:I

    shl-int/lit8 p0, p0, 0x1

    return p0
.end method

.method public static staticRef()Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation

    .line 114
    new-instance v0, Lfx/java/inner/Inner$6;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/java/inner/Inner$6;-><init>(B)V

    return-object v0
.end method

.method private static tagOf()Ljava/lang/String;
    .registers 1

    .line 17
    sget-object v0, Lfx/java/inner/Inner;->tag:Ljava/lang/String;

    return-object v0
.end method

.method public static unboundRef()Ljava/util/function/Function;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Function<",
            "Lfx/java/inner/Inner;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 122
    new-instance v0, Lfx/java/inner/Inner$3;

    const/4 v1, 0x1

    invoke-direct {v0, v1}, Lfx/java/inner/Inner$3;-><init>(B)V

    return-object v0
.end method


# virtual methods
.method public anonymous(I)Lfx/java/inner/Inner$Op;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x10
        }
        names = {
            "k"
        }
    .end annotation

    .line 64
    new-instance v0, Lfx/java/inner/Inner$1;

    invoke-direct {v0, p0, p1}, Lfx/java/inner/Inner$1;-><init>(Lfx/java/inner/Inner;I)V

    return-object v0
.end method

.method public anonymousSubclass()Lfx/java/inner/Inner$Nested;
    .registers 2

    .line 77
    new-instance v0, Lfx/java/inner/Inner$2;

    invoke-direct {v0, p0}, Lfx/java/inner/Inner$2;-><init>(Lfx/java/inner/Inner;)V

    return-object v0
.end method

.method public boundRef()Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 118
    new-instance v0, Lfx/java/inner/Inner$4;

    invoke-direct {v0, p0}, Lfx/java/inner/Inner$4;-><init>(Lfx/java/inner/Inner;)V

    return-object v0
.end method

.method public lambda(I)Lfx/java/inner/Inner$Op;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    .line 99
    new-instance v0, Lfx/java/inner/Inner$8;

    invoke-direct {v0, p0, p1}, Lfx/java/inner/Inner$8;-><init>(Lfx/java/inner/Inner;I)V

    return-object v0
.end method

.method public local(I)Lfx/java/inner/Inner$Op;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    mul-int/lit8 p1, p1, 0xa

    .line 94
    new-instance v0, Lfx/java/inner/Inner$1LocalOp;

    invoke-direct {v0, p0, p1}, Lfx/java/inner/Inner$1LocalOp;-><init>(Lfx/java/inner/Inner;I)V

    return-object v0
.end method

.method public makeIn()Lfx/java/inner/Inner$In;
    .registers 2

    .line 54
    new-instance v0, Lfx/java/inner/Inner$In;

    invoke-direct {v0, p0}, Lfx/java/inner/Inner$In;-><init>(Lfx/java/inner/Inner;)V

    return-object v0
.end method

.method public makeInOf(Lfx/java/inner/Inner;)Lfx/java/inner/Inner$In;
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "other"
        }
    .end annotation

    .line 59
    new-instance p0, Lfx/java/inner/Inner$In;

    invoke-static {p1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;

    invoke-direct {p0, p1}, Lfx/java/inner/Inner$In;-><init>(Lfx/java/inner/Inner;)V

    return-object p0
.end method

.method public mutating()Ljava/lang/Runnable;
    .registers 2

    .line 109
    new-instance v0, Lfx/java/inner/Inner$5;

    invoke-direct {v0, p0}, Lfx/java/inner/Inner$5;-><init>(Lfx/java/inner/Inner;)V

    return-object v0
.end method

.method public useAll()I
    .registers 6

    .line 135
    invoke-virtual {p0}, Lfx/java/inner/Inner;->makeIn()Lfx/java/inner/Inner$In;

    move-result-object v0

    const/4 v1, 0x3

    .line 136
    invoke-virtual {v0, v1}, Lfx/java/inner/Inner$In;->write(I)V

    .line 137
    invoke-virtual {v0}, Lfx/java/inner/Inner$In;->read()I

    move-result v2

    invoke-virtual {v0}, Lfx/java/inner/Inner$In;->outer()Lfx/java/inner/Inner;

    move-result-object v0

    iget v0, v0, Lfx/java/inner/Inner;->secret:I

    add-int/2addr v2, v0

    const/4 v0, 0x1

    .line 138
    invoke-virtual {p0, v0}, Lfx/java/inner/Inner;->anonymous(I)Lfx/java/inner/Inner$Op;

    move-result-object v3

    const/4 v4, 0x2

    invoke-interface {v3, v4}, Lfx/java/inner/Inner$Op;->apply(I)I

    move-result v3

    add-int/2addr v3, v2

    .line 139
    invoke-virtual {p0}, Lfx/java/inner/Inner;->anonymousSubclass()Lfx/java/inner/Inner$Nested;

    move-result-object v2

    invoke-virtual {v2, v1}, Lfx/java/inner/Inner$Nested;->twice(I)I

    move-result v2

    add-int/2addr v2, v3

    const/4 v3, 0x4

    .line 140
    invoke-virtual {p0, v3}, Lfx/java/inner/Inner;->local(I)Lfx/java/inner/Inner$Op;

    move-result-object v3

    const/4 v4, 0x5

    invoke-interface {v3, v4}, Lfx/java/inner/Inner$Op;->apply(I)I

    move-result v3

    add-int/2addr v3, v2

    const/4 v2, 0x6

    .line 141
    invoke-virtual {p0, v2}, Lfx/java/inner/Inner;->lambda(I)Lfx/java/inner/Inner$Op;

    move-result-object v2

    const/4 v4, 0x7

    invoke-interface {v2, v4}, Lfx/java/inner/Inner$Op;->apply(I)I

    move-result v2

    add-int/2addr v2, v3

    .line 142
    invoke-static {}, Lfx/java/inner/Inner;->nonCapturing()Lfx/java/inner/Inner$Op;

    move-result-object v3

    const/16 v4, 0x8

    invoke-interface {v3, v4}, Lfx/java/inner/Inner$Op;->apply(I)I

    move-result v3

    add-int/2addr v3, v2

    .line 143
    invoke-virtual {p0}, Lfx/java/inner/Inner;->mutating()Ljava/lang/Runnable;

    move-result-object v2

    invoke-interface {v2}, Ljava/lang/Runnable;->run()V

    .line 144
    invoke-static {}, Lfx/java/inner/Inner;->staticRef()Ljava/util/function/Supplier;

    move-result-object v2

    invoke-interface {v2}, Ljava/util/function/Supplier;->get()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/lang/String;

    invoke-virtual {v2}, Ljava/lang/String;->length()I

    move-result v2

    add-int/2addr v2, v3

    .line 145
    invoke-virtual {p0}, Lfx/java/inner/Inner;->boundRef()Ljava/util/function/Supplier;

    move-result-object v3

    invoke-interface {v3}, Ljava/util/function/Supplier;->get()Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ljava/lang/Integer;

    invoke-virtual {v3}, Ljava/lang/Integer;->intValue()I

    move-result v3

    add-int/2addr v3, v2

    .line 146
    invoke-static {}, Lfx/java/inner/Inner;->unboundRef()Ljava/util/function/Function;

    move-result-object v2

    invoke-interface {v2, p0}, Ljava/util/function/Function;->apply(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    check-cast p0, Ljava/lang/Integer;

    invoke-virtual {p0}, Ljava/lang/Integer;->intValue()I

    move-result p0

    add-int/2addr p0, v3

    .line 147
    invoke-static {}, Lfx/java/inner/Inner;->constructorRef()Ljava/util/function/Supplier;

    move-result-object v2

    invoke-interface {v2}, Ljava/util/function/Supplier;->get()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Lfx/java/inner/Inner;

    iget v2, v2, Lfx/java/inner/Inner;->secret:I

    add-int/2addr p0, v2

    .line 148
    invoke-static {}, Lfx/java/inner/Inner;->arrayConstructorRef()Ljava/util/function/Function;

    move-result-object v2

    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    invoke-interface {v2, v1}, Ljava/util/function/Function;->apply(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    check-cast v1, [I

    array-length v1, v1

    add-int/2addr p0, v1

    .line 149
    new-instance v1, Lfx/java/inner/Inner$Nested;

    invoke-direct {v1}, Lfx/java/inner/Inner$Nested;-><init>()V

    invoke-virtual {v1, v0}, Lfx/java/inner/Inner$Nested;->twice(I)I

    move-result v0

    new-instance v1, Lfx/java/inner/Inner$Nested$Deep;

    invoke-direct {v1}, Lfx/java/inner/Inner$Nested$Deep;-><init>()V

    iget v1, v1, Lfx/java/inner/Inner$Nested$Deep;->depth:I

    add-int/2addr v0, v1

    add-int/2addr v0, p0

    return v0
.end method
