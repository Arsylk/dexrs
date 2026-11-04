.class public Lfx/java/annotations/Annotations$Subject;
.super Ljava/lang/Object;
.source "Annotations.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/annotations/Annotations;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Subject"
.end annotation

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/annotations/Annotations$Subject$Local;
    }
.end annotation

.annotation runtime Lfx/java/annotations/Annotations$Every;
    b = -0x1t
    bytes = {
        -0x80t
    }
    c = '\uffff'
    d = -Infinity
    f = NaNf
    i = -0x80000000
    ints = {}
    l = 0x7fffffffffffffffL
    level = .enum Lfx/java/annotations/Annotations$Level;->HIGH:Lfx/java/annotations/Annotations$Level;
    levels = {}
    nested = .subannotation Lfx/java/annotations/Annotations$Inner;
        ids = {
            0x1,
            0x2
        }
        name = "n"
    .end subannotation
    nesteds = {}
    s = -0x2s
    str = "x\u0000y\u00e9"
    strs = {
        "",
        "z"
    }
    type = Lfx/java/annotations/Annotations;
    types = {
        V,
        [J,
        Lfx/java/annotations/Annotations$Level;
    }
    z = false
.end annotation

.annotation runtime Lfx/java/annotations/Annotations$Marker;
.end annotation

.annotation runtime Lfx/java/annotations/Annotations$Named;
    value = "subject"
.end annotation


# static fields
.field public static final CONST:Ljava/lang/String; = "c"
    .annotation runtime Lfx/java/annotations/Annotations$Every;
        c = '\u0000'
        d = -0.0
        f = 0.0f
        i = 0x2a
        l = -0x1L
    .end annotation
.end field

.field public static sfield:I
    .annotation runtime Lfx/java/annotations/Annotations$Named;
        value = "static-field"
    .end annotation
.end field


# instance fields
.field public field:I
    .annotation runtime Lfx/java/annotations/Annotations$Every;
    .end annotation

    .annotation runtime Lfx/java/annotations/Annotations$Marker;
    .end annotation
.end field


# direct methods
.method public constructor <init>()V
    .registers 1
    .annotation runtime Lfx/java/annotations/Annotations$Marker;
    .end annotation

    .line 117
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public deprecated()V
    .registers 1
    .annotation runtime Ljava/lang/Deprecated;
    .end annotation

    return-void
.end method

.method public generic(Ljava/util/List;)Ljava/lang/Comparable;
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T::",
            "Ljava/lang/Comparable<",
            "TT;>;>(",
            "Ljava/util/List<",
            "+TT;>;)TT;"
        }
    .end annotation

    const/4 p0, 0x0

    .line 147
    invoke-interface {p1, p0}, Ljava/util/List;->get(I)Ljava/lang/Object;

    move-result-object p0

    check-cast p0, Ljava/lang/Comparable;

    return-object p0
.end method

.method public local()V
    .registers 1
    .annotation runtime Lfx/java/annotations/Annotations$Subject$Local;
    .end annotation

    return-void
.end method

.method public method(ILjava/lang/String;J)I
    .registers 5
    .param p1    # I
        .annotation runtime Lfx/java/annotations/Annotations$Marker;
        .end annotation
    .end param
    .param p2    # Ljava/lang/String;
        .annotation runtime Lfx/java/annotations/Annotations$Every;
            str = "p"
        .end annotation
    .end param
    .param p3    # J
        .annotation runtime Lfx/java/annotations/Annotations$Inner;
        .end annotation
    .end param
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c"
        }
    .end annotation

    .annotation runtime Lfx/java/annotations/Annotations$Every;
        ints = {
            0x7
        }
        strs = {
            "only"
        }
    .end annotation

    .annotation runtime Lfx/java/annotations/Annotations$Marker;
    .end annotation

    .line 124
    invoke-virtual {p2}, Ljava/lang/String;->length()I

    move-result p0

    add-int/2addr p1, p0

    long-to-int p0, p3

    add-int/2addr p1, p0

    return p1
.end method

.method public secondParam(II)V
    .registers 3
    .param p2    # I
        .annotation runtime Lfx/java/annotations/Annotations$Marker;
        .end annotation
    .end param
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    return-void
.end method

.method public suppressed()V
    .registers 1

    return-void
.end method

.method public throwing()V
    .registers 1
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;,
            Ljava/lang/InterruptedException;
        }
    .end annotation

    return-void
.end method
