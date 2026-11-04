# Annotation classes written by hand, with element defaults for every kind.
.class public abstract interface annotation Lfx/smali/misc/Every;
.super Ljava/lang/Object;
.implements Ljava/lang/annotation/Annotation;
.source "Ann.smali"

.annotation system Ldalvik/annotation/AnnotationDefault;
    value = .subannotation Lfx/smali/misc/Every;
        z = false
        b = 0x1t
        s = 0x2s
        c = 'c'
        i = 0x4
        l = 0x5L
        f = 6.5f
        d = 7.5
        str = "s"
        type = Ljava/lang/Object;
        enumValue = .enum Lfx/smali/misc/Color;->RED:Lfx/smali/misc/Color;
        ints = { 0x1, 0x2, 0x3 }
        empty = {}
        sub = .subannotation Lfx/smali/misc/Inner;
        .end subannotation
    .end subannotation
.end annotation

.annotation runtime Ljava/lang/annotation/Retention;
    value = .enum Ljava/lang/annotation/RetentionPolicy;->RUNTIME:Ljava/lang/annotation/RetentionPolicy;
.end annotation

.method public abstract z()Z
.end method

.method public abstract b()B
.end method

.method public abstract s()S
.end method

.method public abstract c()C
.end method

.method public abstract i()I
.end method

.method public abstract l()J
.end method

.method public abstract f()F
.end method

.method public abstract d()D
.end method

.method public abstract str()Ljava/lang/String;
.end method

.method public abstract type()Ljava/lang/Class;
.end method

.method public abstract typePrim()Ljava/lang/Class;
.end method

.method public abstract typeVoid()Ljava/lang/Class;
.end method

.method public abstract enumValue()Lfx/smali/misc/Color;
.end method

.method public abstract ints()[I
.end method

.method public abstract empty()[I
.end method

.method public abstract nested()[[B
.end method

.method public abstract strings()[Ljava/lang/String;
.end method

.method public abstract types()[Ljava/lang/Class;
.end method

.method public abstract enums()[Lfx/smali/misc/Color;
.end method

.method public abstract sub()Lfx/smali/misc/Inner;
.end method

.method public abstract subs()[Lfx/smali/misc/Inner;
.end method
