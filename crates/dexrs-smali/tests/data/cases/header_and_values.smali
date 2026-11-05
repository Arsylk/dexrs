.class public final Lfx/Values;
.super Ljava/lang/Object;
.source "Values.java"

# interfaces
.implements Ljava/io/Serializable;
.implements Ljava/lang/Runnable;


# annotations
.annotation runtime Lfx/Ann;
    b = -0x80t
    s = 0x1234s
    c = '\''
    i = -0x1
    j = -0x8000000000000000L
    f = -2.5f
    d = 1.0E-5
    str = "tab\there \"quoted\" \u00e9\u4e2d\u0000end"
    t = Ljava/lang/Object;
    fld = Lfx/Values;->x:I
    m = Lfx/Values;->run()V
    e = .enum Lfx/Kind;->ONE:Lfx/Kind;
    arr = {
        0x1,
        {
            true,
            null
        },
        '\u007f'
    }
    empty = {}
    sub = .subannotation Lfx/Inner;
        i = 0x5
        str = "tab\there \"quoted\" \u00e9\u4e2d\u0000end"
    .end subannotation
    nul = null
    bool = false
    mt = (I[J)Ljava/lang/String;
    mh = invoke-static@Lfx/Values;->run()V
.end annotation

.annotation build Lfx/Build;
.end annotation
